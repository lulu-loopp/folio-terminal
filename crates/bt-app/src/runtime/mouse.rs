//! `mouse` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use crate::TerminalPane;
use crate::runtime::files::{files_row_activation, press_files_node};
use crate::runtime::panes::risen_frame;
use crate::runtime::preview::crumb_segments;
use crate::runtime::preview::{image_finger_pan, image_zoom_notch};
use crate::window_seam::prelude::*;
use crate::{
    ApplicationChange, BrokerAim, DividerDrag, DividerGrip, Drag, DragBroker, DragCarry, DragGuard,
    DragLatch, DragRelease, DragSource, DropBatch, DropLanding, Fading, FilesFocusArrival,
    FloatDrag, FloatDragKind, FloatGrasp, FloatHeadPress, GlassHere, HoverFloat,
    IN_PANE_SURFACES_TOP_FIRST, ImageGrasp, InPaneSurface, LeafId, MathHoverExit, MouseRoute,
    OVER_IN_PANE_TOP_FIRST, OverInPane, OverWheel, OwnPress, OwnTrigger, PanePress, PasteTarget,
    PointerTarget, PopoverTrigger, Popup, PressAfterBlur, PressedCellTarget, PreviewBodyRung,
    PreviewSurface, RenameExit, RenameSubject, RowActivation, RowHost, RowPayload, RowPayloadKind,
    RowPress, Runtime, SpringGate, TabClick, TabId, TearGrip, TerminalColumnDrag,
    TerminalReference, TerminalThumbDrag, UserInputKind, WebHeadVerb, WheelAxis, WheelBurst,
    WheelHand, WheelRoute, files, first_run, float, formula_tools, hang_watch, input, marks,
    mouse_trace, palette, profiles, restore, seats, settings, settling, toast, tooltip, update,
    websheet, wheel_zoom_notches,
};
use crate::{TextSizeAim, TextStep};
use anyhow::Context;
use anyhow::Result;
use bt_layout::{SeatId, SeatLayout};
use bt_render::{CursorStyle, FrameSource, FrameTrigger, MathHitTarget, set_cursor_style};
use bt_term::{MouseTracking, TerminalModes};
use bt_viewport::ViewportFrame;
use bt_viewport::horizontal::ContentColumn;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::Instant;
use winit::dpi::PhysicalPosition;
use winit::event::{ElementState, MouseButton, MouseScrollDelta};
use winit::keyboard::ModifiersState;

impl<B: Backend> Runtime<'_, B> {
    /// The ghost's own layer, or nothing when nothing is in the hand (J114-J116).
    ///
    /// Nothing is built for a drag whose landing is already showing itself
    /// ([`DropLanding::shows_itself`]) — not built and then hidden, because an
    /// invisible layer still costs a text shaping pass and a raster lookup every
    /// frame the pointer moves, and "not drawn" is the same picture either way.
    pub(in crate::runtime) fn drag_ghost_layer(&mut self) -> marks::Band {
        // **F2 — the visitor's ghost, laid out at *this* window's scale.**
        //
        // The four facts it says arrived on the broker ([`GhostFace`]); where
        // they sit is this window's own arithmetic, which is the whole of
        // 「混合 DPI 下幽灵尺寸随所在窗」 — one label, measured against the font
        // size the window it is over draws chrome at, so a tab carried from a
        // 100% display onto a 200% one grows as it crosses rather than staying
        // the size of the window it left. It yields to the stand-in on exactly
        // the same terms a local ghost does ([`DropLanding::shows_itself`]).
        let visiting = self.window.foreign.as_ref().and_then(|visit| {
            visit
                .landing
                .is_none_or(|landing| !landing.shows_itself())
                .then(|| {
                    (
                        visit.pointer,
                        visit.face.mark,
                        visit.face.mark_logical,
                        visit.face.colour,
                        visit.face.text.clone(),
                    )
                })
        });
        let (pointer, mark, mark_logical, mark_color, text) = match visiting {
            Some(visiting) => visiting,
            None => {
                let Some(drag) = self.held_drag().filter(|drag| drag.ghost_is_shown()) else {
                    self.forget_the_ghost();
                    return marks::Band::default();
                };
                let (pointer, source) = (drag.pointer, drag.source.clone());
                let palette = bt_render::chrome_palette();
                let Some((mark, mark_logical, mark_color, text)) =
                    self.drag_label(&source, palette)
                else {
                    self.forget_the_ghost();
                    return marks::Band::default();
                };
                (pointer, mark, mark_logical, mark_color, text)
            }
        };
        let scale = self.window.renderer.scale_factor() as f32;
        // Only the font knows how wide a line is, so the measuring happens here,
        // beside the renderer, exactly as the tip's and the badge's do.
        let width = self.window.renderer.measure_chrome_text(
            &mut self.app.gpu,
            &text,
            bt_render::DRAG_GHOST_FONT_LOGICAL_PX * scale,
        );
        // **And whether the hand has left every glass of ours** (丙2). The
        // visitor's ghost is never this: a window drawing somebody else's
        // payload is by definition a window the hand is over.
        let tearing_out = (self.window.foreign.is_none() && self.window.tearing_out).then(|| {
            let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
            seats::TearOutGhost {
                surface: [width as f32, height as f32],
            }
        });
        let layout = seats::drag_ghost_layout(
            [pointer.x as f32, pointer.y as f32],
            mark_logical,
            width,
            scale,
            tearing_out,
        );
        // **The ghost fades in, and it does not fade out** (the animation slice's
        // second half, `bt_render::DRAG_GHOST_FADE`).
        //
        // In, because the frame a press becomes a *carry* is a real event with
        // nothing else to announce it: the pointer crosses the threshold and a
        // card appears under it out of nothing. Ninety milliseconds makes that a
        // moment instead of a flicker.
        //
        // Out, never: the ghost's whole job ends the instant the thing is let go
        // of, and it is handed to the landing that is already animating in its
        // place ([`DropLanding::shows_itself`], and the same `Vec::new()` above
        // for a drag that ended). A ghost lingering over the slot the thing has
        // already dropped into would be the picture disagreeing with the fact —
        // `pane 关闭不为动画持尸` one surface along. So the way down is
        // [`settling::Settling::forget`] and not a fade.
        //
        // And the *position* is untouched by any of this. It is the pointer's, on
        // every frame, with no easing whatever — the plan's own red line.
        let ink = self.window.settling.settle(
            &Fading::DragGhost,
            0.0,
            settling::Toward::eased(1.0, bt_render::DRAG_GHOST_FADE),
            Instant::now(),
            self.app.motion,
        );
        let ghost = seats::build_drag_ghost(
            &layout,
            mark,
            mark_color,
            &text,
            scale,
            bt_render::chrome_palette(),
        );
        // Off the glass the ghost is held at this window's edge rather than at
        // the hand, so it is drawn back a little to stop it asserting a position
        // it has not got — [`seats::TEAR_OUT_GHOST_OPACITY`].
        let held_back = if tearing_out.is_some() {
            seats::TEAR_OUT_GHOST_OPACITY
        } else {
            1.0
        };
        // **One surface at that opacity** (ticket 46): the plate, its hairline,
        // its mark and its name drawn whole and put back once. Folded into the
        // layer's own opacity instead, every fill of the ghost was faded on its
        // own, and at 0.7 the hairline showed through the face for as long as
        // the ghost was held off the glass (the fade audit's row 31).
        marks::Band::surface(vec![ghost], ink * held_back, [0.0, 0.0])
    }

    /// What the ghost says — `dragLabel(d)`, mock-up 6734-6751.
    ///
    /// "the mark, then the title", and the title is the **short** one: a pane's
    /// head answers "where is this" with the whole path and a label riding the
    /// pointer answers "which one is this" with the last segment alone (C28, and
    /// `seat_short_caption`'s own note). A tab already has exactly one name and
    /// takes it unchanged — `focusedLeaf(tabById(d.wsId))` in the mock-up is how
    /// a tab finds a name at all, and here the tab has been carrying its own
    /// since T1.
    pub(in crate::runtime) fn drag_label(
        &self,
        source: &DragSource,
        palette: bt_render::ChromePalette,
    ) -> Option<(marks::ChromeMark, f32, [u8; 3], String)> {
        match source {
            DragSource::Tab(id) => {
                let tab = self
                    .window
                    .tabs
                    .iter()
                    .find(|candidate| candidate.id == *id)?;
                Some((
                    // The tab's own mark, by the same `identityLeaf` rule the
                    // strip draws it with — a ghost is a picture of the tab it
                    // was lifted out of, so the two must not disagree about what
                    // that tab is.
                    tab.tab_mark(&{
                        let favicons = self.app.favicons.borrow();
                        self.window
                            .web
                            .iter()
                            .map(|(leaf, web)| (*leaf, favicons.of_url(&web.page().url)))
                            .collect()
                    }),
                    bt_render::WINDOW_TAB_MARK_LOGICAL_PX,
                    palette.accent,
                    tab.display_title(),
                ))
            }
            DragSource::Pane(leaf) => {
                // Through the pane's own tab (§7.1.6k) — after a spring the view
                // has moved and the pane has not, and a ghost that went blank at
                // that moment would be the hand emptying halfway through the
                // gesture.
                let tab = self.tab_state(leaf.tab)?;
                let seat = leaf.seat;
                let kind = tab.seats.tree().find_seat(seat)?.kind;
                let (mark, size, colour) = seats::pane_mark(
                    kind,
                    tab.sessions
                        .get(&seat)
                        .map(|TerminalPane { session: leaf, .. }| {
                            profiles::identity_mark(&leaf.launch_facts().profile)
                        }),
                    palette,
                );
                // The dragged seat's own name, by id — the ghost and the
                // stand-in it hands off to are two pictures of one pane, so they
                // read the same door ([`Runtime::strip_stand_in`]).
                let name = tab.terminal_name(seat);
                let files_name = tab.files_head_name(seat);
                let title = tab.preview_head_name(seat);
                Some((
                    mark,
                    size,
                    colour,
                    seats::seat_short_caption(
                        kind,
                        title.as_deref(),
                        name.as_deref(),
                        files_name.as_deref(),
                    )
                    .to_owned(),
                ))
            }
            // **P87 — a row travels as its identity, and the target decides the
            // verb.** So the ghost says what the thing *is* and never what will
            // become of it: the same label rides the pointer over a preview it
            // will fill, over an edge it will split and over a terminal that
            // will refuse it. `dragLabel`'s own comment (6811-6828) is that
            // sentence, and it is why the mark here is the leaf mark this
            // payload would land as rather than a fourth glyph invented for
            // dragging — a page for a file, a folder for a folder, exactly what
            // the pane it becomes will wear in its head.
            DragSource::Row(payload) => {
                let (mark, size, colour) =
                    seats::pane_mark(payload.kind.leaf_kind(), None, palette);
                Some((mark, size, colour, payload.name.clone()))
            }
        }
    }

    /// **Which hover panel holds the glass**, if one does — [`HoverFloat`]'s
    /// declaration order, highest first.
    ///
    /// Read off the live state rather than remembered: "is a menu up" and "is
    /// the flyout still inside its closing grace" are facts those hosts already
    /// own, and a second copy of them is a copy that goes stale on whichever
    /// path forgets to write it.
    pub(in crate::runtime) fn hover_float_up(&self) -> Option<HoverFloat> {
        HoverFloat::holding(|who| self.hover_float_is_up(who))
    }

    /// Whether one named panel is on the glass. The window's half of
    /// [`HoverFloat::holding`] — this is where the facts live, and the rule
    /// itself lives beside the enum where it can be tested.
    pub(crate) fn hover_float_is_up(&self, who: HoverFloat) -> bool {
        match who {
            HoverFloat::Menu => self.popups_up().any().is_some(),
            // The **peek** only. A pinned float is a place (§7.1.2) and is on
            // nobody's exclusion list.
            HoverFloat::Flyout => self.window.float.peek_id().is_some(),
            // A card with a `due` is an intent, not a panel: nothing is on the
            // glass for those 350ms, so nothing is being covered.
            HoverFloat::Glance => self
                .window
                .file_peek
                .as_ref()
                .is_some_and(|peek| peek.clock.is_shown()),
            HoverFloat::LayoutPeek => self.window.layout_peek.active().is_some(),
        }
    }

    /// Whether `who`'s clock may run right now: the glass is free, or it is
    /// already `who`'s.
    pub(in crate::runtime) fn hover_float_free(&self, who: HoverFloat) -> bool {
        who.free(|other| self.hover_float_is_up(other))
    }

    /// Take down every hover panel but `keep`, and report whether anything went.
    ///
    /// The intents go with the panels. A flyout dismissed while its own
    /// `settling` was still maturing would re-open itself 180ms later under a
    /// pointer that had not moved — G87's bug, and it is exactly as true when
    /// the dismissal comes from this list as when it comes from Esc.
    pub(in crate::runtime) fn close_hover_floats_except(&mut self, keep: HoverFloat) -> bool {
        let mut went = false;
        for who in keep.others() {
            match who {
                // Menus are [`Popup`]'s list and are closed through it. Nothing
                // a hover raises may take one down — see `close_popups_except`,
                // which is the only caller that passes `Menu` and the only door
                // this arm would ever be reached through.
                HoverFloat::Menu => {}
                HoverFloat::Flyout => {
                    self.window.float.disarm();
                    // **A press *inside* the window is not a press against it.**
                    // §7.1.2 and [`Self::open_file_menu`]'s own note: a float is
                    // a place rather than a popup, and the menus raised on one
                    // are very often about a row inside it — dismissing it here
                    // would answer the question by deleting its subject. So the
                    // peek goes on a menu raised somewhere *else*, which is the
                    // ordinary "a press away puts a transient surface away", and
                    // stays under a menu raised on itself.
                    //
                    // A keyboard-raised menu is covered by the same reading and
                    // not by an exception: a peek never takes the keyboard
                    // (§7.1.2), so a menu a key raised is never about one.
                    if let Some(id) = self.window.float.peek_id() {
                        let on_it = self.window.pointer_position.is_some_and(
                            |at| matches!(self.float_hit_at(at), Some((hit, _)) if hit == id),
                        );
                        if !on_it {
                            self.window.float.dismiss(id, Instant::now());
                            went = true;
                        }
                    }
                }
                HoverFloat::Glance => went |= self.hide_file_peek(),
                HoverFloat::LayoutPeek => went |= self.window.layout_peek.hide(),
            }
        }
        went
    }

    /// **Ask every hover intent again, with the hand where it already is.**
    ///
    /// The exclusion above is a rule about *arming*, and a rule about arming has
    /// a debt: the arming happens on `pointermove`, and the thing that was
    /// blocking it goes away on a *clock*. A flyout's 420ms grace runs out under
    /// a pointer resting on the `⌄` beside it, and without this the menu refused
    /// at 0ms would never be offered again — the hand would have to twitch to
    /// buy a second opinion. `UI-UX.md` §十 1b names that failure and its fix in
    /// one line: **判定要在「答案可能变了」的时候做，不是只在「指针动了」的时候
    /// 做**, using the pointer's remembered position.
    ///
    /// Called once, from the tail of the tick, and only on the pass where the
    /// glass actually came free — so a window with nothing hovering pays
    /// nothing.
    pub(in crate::runtime) fn rearm_hover_intents(&mut self, now: Instant) -> Result<()> {
        let Some(position) = self.window.pointer_position else {
            return Ok(());
        };
        self.observe_chevrons(Some(position), now);
        // The flyout's and the glance's intents, asked again on the move's own terms: neither is
        // armed under a held gesture (T-POINTER-CAPTURE R-7, cut 6).
        let held = self.a_gesture_holds_the_pointer();
        let trigger = (self.hover_float_free(HoverFloat::Flyout) && !held)
            .then(|| self.float_trigger_at(position))
            .flatten();
        self.window.float.observe(trigger, now);
        if !held {
            let row = self.glancing_row_at(position);
            // And the foot's hover on whatever card is left (0.4.4 ticket 41).
            let owed = self.observe_file_peek(row, now) | self.relight_file_peek_foot();
            if owed && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
        }
        let tab = self
            .hover_float_free(HoverFloat::LayoutPeek)
            .then(|| self.layout_peek_target_at(position))
            .flatten();
        self.note_layout_peek(tab)
    }

    /// **Put a caret shape in force for the process** (multiwindow slice E1).
    ///
    /// `CURSOR_STYLE` is one `AtomicU64` for the whole process — there is one
    /// caret shape the way there is one theme, and for the same reason (§2.8).
    /// So this is the third verb whose door is a settings row in one window and
    /// whose effect is every window's, and it goes down the channel the other
    /// two go down rather than publishing a frame for the window the row
    /// happened to be pressed in and leaving its siblings drawing the old
    /// shape. The file is marked dirty here and only here: the caret shape is a
    /// top-level key of `session.json` (§2.7), so it is written once no matter
    /// how many windows redraw for it.
    pub(crate) fn apply_cursor_style(&mut self, style: CursorStyle) -> Result<bool> {
        if !set_cursor_style(style) {
            return Ok(false);
        }
        self.mark_session_dirty(Instant::now());
        self.note_application_change(ApplicationChange {
            font: false,
            look: false,
            caret: true,
            option: false,
            paid_by: Some(self.window.window.id()),
        });
        self.adopt_new_cursor_style()?;
        Ok(true)
    }

    /// **What one window owes a caret change** — a frame, and nothing else.
    ///
    /// Its own verb for [`Self::adopt_terminal_font`]'s reason: it is owed
    /// twice, once by the window whose settings row was pressed and once by
    /// every other window, and one body is what keeps those two from becoming
    /// two answers. The body is a whole-window publish rather than the chrome
    /// present [`Self::publish_chrome_frame`] would take, because the caret is
    /// drawn into the terminal picture: the shape is read at draw time out of
    /// the process static (`bt_render::cursor_pixel_bounds`), so the picture on
    /// the glass is the one thing that is now wrong.
    pub(in crate::runtime) fn adopt_new_cursor_style(&mut self) -> Result<()> {
        self.publish_frame(FrameTrigger {
            occurred_at: Instant::now(),
            source: FrameSource::Expose,
        })
    }

    /// Light the foot mark the pointer is on, and put the last one out.
    ///
    /// **No wake.** The vertical bar's hover bumps its clock, because a pointer
    /// in its lane is a standing reason for it to be up; a pointer on the last
    /// row is not, and bumping the clock here would keep an already-fading mark
    /// alive under a hand that had come for the prompt.
    pub(in crate::runtime) fn note_terminal_column_hover(
        &mut self,
        position: Option<PhysicalPosition<f64>>,
    ) -> Result<()> {
        let over = position
            .and_then(|position| self.terminal_column_bar_under(position))
            .map(|(seat, _)| seat);
        if over == self.terminal_column_hover {
            return Ok(());
        }
        self.terminal_column_hover = over;
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Arm the six pixels on a tree row, whichever host it is in (P81).
    ///
    /// **It consumes nothing and decides nothing**, which is exactly the
    /// mock-up's arrangement and the reason the threshold is quoted in P81's own
    /// text: the press goes on to select the row, fold the folder and count
    /// towards a double-click, and the latch waits beside all three. A row that
    /// is not a node arms nothing, so a press on "Loading …" cannot become a
    /// drag of a sentence.
    fn arm_row_press(&mut self, host: RowHost, index: usize, position: PhysicalPosition<f64>) {
        self.drop_tab_press();
        self.drop_pane_press();
        let Some((_, rows)) = self.host_rows(host) else {
            return;
        };
        let Some(row) = rows.get(index).filter(|row| row.is_node()) else {
            return;
        };
        let key = row.key.clone();
        let Some(rect) = self.row_geometry(host).map(|tree| tree.row_rect(index)) else {
            return;
        };
        self.latch_row_press(RowPress {
            host,
            key,
            rect,
            latch: DragLatch::new(position),
        });
    }

    /// The press on a row has travelled six pixels, so the row is in the air
    /// (P81).
    ///
    /// The payload is resolved **here** rather than at the press, and against
    /// the tree as it stands now: a directory that finished loading while the
    /// button was down has moved every row below it, and a payload taken at the
    /// press would name the file that used to be under the pointer.
    fn begin_row_drag(&mut self, press: RowPress, position: PhysicalPosition<f64>) -> Result<()> {
        let Some(payload) = self.row_payload(press.host, &press.key) else {
            return Ok(());
        };
        self.begin_drag(
            DragSource::Row(payload),
            DragCarry::Pane,
            position,
            Some(press.rect),
        )
    }

    /// **The content verbs** (L141/L142) — the drop that moves no pane.
    ///
    /// Two sentences, and each is the verb that surface already has: a file
    /// lands on a preview through the same door the tree's own double-click uses
    /// ([`Self::open_preview_onto`]), and a folder re-roots a column through the
    /// same door the root menu uses ([`Self::reroot_files_column`]). Neither is
    /// re-implemented here, and that is what makes "dropping a file on a preview
    /// is the same as opening it there" true rather than nearly true — the pool
    /// lookup, the view memory and the expansion-set reset all come along
    /// without being remembered a second time.
    pub(in crate::runtime) fn retarget_row_drop(
        &mut self,
        payload: &RowPayload,
        target: SeatId,
    ) -> Result<()> {
        match payload.kind {
            RowPayloadKind::File => {
                self.open_preview_onto(self.preview_here(target), payload.path.clone())
            }
            RowPayloadKind::Folder => {
                let root = payload.path.display().to_string();
                self.reroot_files_column(target, &root)
            }
        }
    }

    /// **[`Self::terminal_reference_at`], answered once per cell per pointer event** (audit 3
    /// C-2).
    ///
    /// One `CursorMoved` puts the same question to three surfaces —
    /// [`Self::folder_reference_trigger`], [`Self::terminal_reference_cell`] and
    /// [`Self::peek_target`] — and each of them resolved the cell from scratch. Three answers
    /// about one cell is not three facts; it is one fact derived three times, which is what rule 3
    /// of `docs/CONVENTIONS.md` §十 is about, and while the derivation reached the disk it was six
    /// blocking syscalls per motion event.
    ///
    /// **Only a pointer event may read it.** The memo is emptied at the top of
    /// [`Self::pointer_moved`] and nothing between that line and these three reads can change what
    /// a reference resolves to. Every other caller — the float's rectangle, the glance's row
    /// geometry, the card's subject — is answering a *frame* and calls the resolution directly,
    /// because a frame may be composed at any time and an answer from the last pointer event would
    /// be a reference at a place the pointer has left.
    pub(crate) fn pointer_reference_at(
        &self,
        seat: SeatId,
        cell: u32,
    ) -> Option<TerminalReference> {
        answered_once(&self.window.pointer_reference, (seat, cell), || {
            self.terminal_reference_at(seat, cell)
        })
    }

    /// **The terminal menu's hover, with the safety triangle in it** — the pane
    /// menu's own four steps, on the second door.
    ///
    /// Its own function rather than the three lines every other popup's hover
    /// takes, for [`Runtime::drive_pane_menu_hover`]'s reason: since §7.1.6i's
    /// floor this menu can have a *child*, so what the highlight does when the
    /// pointer leaves a row is no longer "the new row takes it" but "the new row
    /// takes it unless the hand is on its way to the child".
    pub(in crate::runtime) fn drive_term_menu_hover(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        let Some(layout) = self.term_menu_layout() else {
            return Ok(false);
        };
        let hit = profiles::term_menu_hit(&layout, position.x, position.y);
        let submenu = layout.submenu_frame();
        let to = [position.x as f32, position.y as f32];
        let now = Instant::now();
        let heading = profiles::TermMenuHit::Row(profiles::TermMenuEntry::Pane(
            profiles::PaneMenuRow::SplitWith,
        ));
        let Some(menu) = self.window.term_menu.as_mut() else {
            return Ok(false);
        };
        let hovering_child = layout.on_submenu(to[0], to[1]) || hit == Some(heading);
        let was_open = menu.submenu_open;
        let mut held = false;
        if let Some(submenu) = submenu
            && !hovering_child
        {
            let from = menu.pointer_was.unwrap_or(to);
            if profiles::safe_triangle_holds(from, to, submenu) {
                let until = *menu
                    .submenu_hold_until
                    .get_or_insert(now + profiles::SUBMENU_SAFE_HOLD);
                held = now < until;
            }
            if !held {
                menu.submenu_open = false;
                menu.submenu_hold_until = None;
            }
        } else {
            menu.submenu_hold_until = None;
        }
        if !held {
            menu.pointer_was = Some(to);
        }
        let hovered = match hit {
            Some(profiles::TermMenuHit::Row(entry)) => Some(profiles::TermMenuHover::Row(entry)),
            Some(profiles::TermMenuHit::Submenu(index)) => {
                Some(profiles::TermMenuHover::Submenu(index))
            }
            // The padding, a greyed row, and everywhere outside: nothing is lit.
            // A menu whose last-hovered row stayed lit while the pointer sat in
            // its own margin would be a menu Enter could fire from a place that
            // looks idle.
            Some(profiles::TermMenuHit::Surface) | None => None,
        };
        let mut changed = menu.submenu_open != was_open;
        if !held && menu.hover != hovered {
            menu.hover = hovered;
            menu.lit_by = profiles::LitBy::Pointer;
            changed = true;
        }
        // Resting on the heading opens the child, on the same 250ms every `⌄` in
        // the house takes. Armed here and matured in `advance_term_menu`.
        if hit == Some(heading) && !menu.submenu_open {
            menu.submenu_hold_until
                .get_or_insert(now + profiles::CHEVRON_HOVER_OPEN_DELAY);
        }
        let inside = hit.is_some();
        if changed && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(inside)
    }

    /// **§7.1.6k — the spring, matured: the window goes to the tab the pane has
    /// been resting on, and the pane stays in the air.**
    ///
    /// It has to fire under a pointer that is not moving at all, which is the
    /// whole reason it is a clock in this pass rather than a branch in
    /// [`Runtime::drive_drag`]: a hand resting on a tab sends no events, so a
    /// dwell driven only by pointer moves would spring on the next thing to
    /// twitch and never on stillness. The file peek's own 350ms carries the same
    /// note beside it in the wake set for the same reason.
    ///
    /// **Nothing but the view moves.** No tree is touched, nothing is committed,
    /// and the pane is still filed under the tab it was picked up from — which is
    /// why the tab it came from does not close even when that pane was its last
    /// one. What the switch buys is sight of where you are about to put the
    /// thing; the putting is the release.
    pub(in crate::runtime) fn advance_drag_spring(&mut self, now: Instant) -> Result<()> {
        let Some(drag) = self.held_drag_mut() else {
            return Ok(());
        };
        let Some(tab) = drag.spring.due(now) else {
            return Ok(());
        };
        // Spent before the switch is attempted, not after: the rest has been
        // given its answer either way, and a gate left armed because the tab had
        // been reaped would ask again on every frame for the rest of the drag.
        drag.spring.spend(tab);
        let Some(index) = self.tab_slot_of(tab) else {
            return Ok(());
        };
        self.activate_tab(index, false)
    }

    /// The spring's next wake-up, for the loop's set.
    pub(in crate::runtime) fn drag_spring_deadline(&self) -> Option<Instant> {
        self.held_drag()?.spring.deadline()
    }

    /// **缺陷 #188 — the list runs under a hand that has reached its edge.**
    ///
    /// The user's report is the shape of the bug: a card column with more cards
    /// than fit, a pane carried down to the column's foot, and nothing under the
    /// pointer but the last card that happened to be on screen — no way to reach
    /// the ones below it and no way to see whether the pane had become a card at
    /// all. The window had no edge auto-scroll on any surface (§7.1.6g's own
    /// note, 2026-08-27: *"本仓纵向也没有这样的东西"*), so this is the furniture
    /// arriving rather than a hole being patched.
    ///
    /// **A clock and not a branch in [`Runtime::drive_drag`]**, for
    /// [`Runtime::advance_drag_spring`]'s reason one function above: a hand held
    /// at the edge of a list is a hand that has *stopped moving*, and a scroll
    /// driven by pointer events alone would advance one step per twitch and stand
    /// still under the very gesture it exists for.
    ///
    /// **Three things happen here and they happen in this order**, because each
    /// is the ground the next stands on:
    ///
    /// 1. **The speed is re-read and the clock is wound or stopped.** A hand out
    ///    of the band, or a list already at the end it was heading for, clears
    ///    the instant outright — see [`Drag::autoscroll_ticked_at`] for why that
    ///    is not the same as leaving it to go stale.
    /// 2. **The list moves.** One integration, `speed × elapsed`, clamped by
    ///    [`seats::autoscroll_step`] to the run's own `max_scroll` — so the
    ///    distance travelled is a function of the time that really passed and
    ///    not of how many frames the machine managed to draw.
    /// 3. **The drag is surveyed again against the viewport that is now on
    ///    screen** (the ruling's ③). The slots moved under a pointer that did
    ///    not, so the landing, the insertion caret and — for a card being
    ///    reordered — the carried card's own offset are all stale by exactly the
    ///    distance the list travelled. [`Runtime::drive_drag`] is the one
    ///    function that re-solves all three, and it is spent whole rather than
    ///    partly copied, which is what makes "松手落在当时可见的槽位" true by
    ///    construction instead of by agreement.
    ///
    /// **A service, and therefore never paced** (closure review O4,
    /// 2026-09-18). This stood behind the window's display gate for one turn of
    /// that work's life, on the reasoning that every clock which moves something
    /// on the glass belongs there. It does not. What the gate decides is *who
    /// may ask for a frame of their own*, and this asks for none: step 2 is an
    /// **integrator**, and step 3 publishes through the gesture's own door. A
    /// refused turn therefore does not cost it a step, it costs it the gesture —
    /// a pane printing every five milliseconds refuses the gate for as long as
    /// it prints, so a hand held at the edge of a full strip would have moved
    /// the list nowhere at all for the length of a build log. It is free when
    /// there is no drag: [`Self::drag_autoscroll_aim`] answers `None`. Its own
    /// wake is [`Self::drag_autoscroll_deadline`], which is clamped to the
    /// display frame — that is where the pacing belongs, and the name of this
    /// method says which side of the line it is on.
    pub(in crate::runtime) fn service_drag_autoscroll(&mut self, now: Instant) -> Result<()> {
        let scale = self.window.renderer.scale_factor() as f32;
        let motion = self.app.motion;
        let Some((run, scroll, pointer)) = self.drag_autoscroll_aim(now) else {
            return Ok(());
        };
        let travelling =
            seats::autoscroll_speed(&run, scroll, (pointer.x, pointer.y), scale, motion) != 0.0;
        if !travelling {
            if let Some(drag) = self.held_drag_mut() {
                drag.autoscroll_ticked_at = None;
            }
            return Ok(());
        }
        // Nothing stands between the reading above and the integration below:
        // see this method's own note on why a service is never paced.
        let Some(last) = self.held_drag().and_then(|drag| drag.autoscroll_ticked_at) else {
            // The frame the hand arrived on winds the clock and moves nothing: a
            // step is struck between two instants, and there is only one yet. The
            // wake set has already asked for the second, one frame away.
            if let Some(drag) = self.held_drag_mut() {
                drag.autoscroll_ticked_at = Some(now);
            }
            return Ok(());
        };
        let Some(moved) = seats::autoscroll_step(
            &run,
            scroll,
            (pointer.x, pointer.y),
            scale,
            motion,
            now.saturating_duration_since(last),
        ) else {
            return Ok(());
        };
        self.set_tab_run_scroll(moved);
        // Wound before the re-survey rather than after it, because
        // `drive_drag` rebuilds the drag from a clone taken at its own door: an
        // instant written afterwards would be written onto the struct this line
        // is about to replace.
        if let Some(drag) = self.held_drag_mut() {
            drag.autoscroll_ticked_at = Some(now);
        }
        // The list moved under a stationary pointer, so what it is over changed
        // without the pointer having done anything — [`Runtime::scroll_rail`]'s
        // own line, for its own reason.
        self.window.seat_pointer.hover = self.chrome_target_at(pointer);
        self.drive_drag(pointer)?;
        Ok(())
    }

    /// The auto-scroll's next wake-up, for the loop's set (缺陷 #188).
    ///
    /// Clamped to the window's own display frame on
    /// [`Runtime::next_animation_deadline`]'s terms: asking for anything sooner
    /// would wake the loop to integrate a few microseconds and re-arm the same
    /// deadline, which is a spin wearing a schedule's clothes.
    ///
    /// `None` for every drag that is not currently at an edge — and for every
    /// window with no drag at all — so the ordinary gesture costs no wake-ups.
    /// **And `None` at the ends of the list**, which is what stops a hand parked
    /// at the foot of a fully-scrolled column from waking this window sixty times
    /// a second for as long as it stays there: [`seats::autoscroll_speed`]
    /// answers `0.0` there, and the clock and the deadline read the same answer.
    pub(in crate::runtime) fn drag_autoscroll_deadline(&self, now: Instant) -> Option<Instant> {
        let scale = self.window.renderer.scale_factor() as f32;
        let (run, scroll, pointer) = self.drag_autoscroll_aim(now)?;
        let speed =
            seats::autoscroll_speed(&run, scroll, (pointer.x, pointer.y), scale, self.app.motion);
        if speed == 0.0 {
            return None;
        }
        let tick = self
            .held_drag()
            .and_then(|drag| drag.autoscroll_ticked_at)?
            + self.window.frame_clock.interval();
        Some(self.clamp_animation_deadline(tick))
    }

    /// **Closed by its own trigger** (owner's report 2026-09-13; DESIGN.md
    /// §7.1.6e‴) — the one question every popup's dismissal arm asks, and the one
    /// place the answer is worked out.
    ///
    /// A press that dismisses a popover and lands on that popover's own trigger
    /// is **consumed by the dismissal**: the trigger does not see it. Without
    /// that, one press is answered twice — the arm puts the menu away and the
    /// very same press then reaches the button, which opens it again — and the
    /// button becomes one that cannot shut what it opened. That is what the
    /// owner photographed on the `Open ⌄` pill and on the breadcrumb's `…`.
    ///
    /// **It is the rule and not an exemption.** Five of the six triggered popups
    /// used to spare their own opener here and let it toggle for itself, which
    /// worked only where the opener was a docked `ChromeTarget` and the toggle
    /// was written: a float's branch filter matched neither and re-opened on
    /// every press, exactly as the pill did. Spending the press at the dismissal
    /// makes the trigger's own handler a plain opener again — it is only ever
    /// reached with nothing of its own up.
    ///
    /// Asked **before** the popup is closed, because the answer is about what is
    /// up now; the caller dismisses on [`OwnPress::dismisses`] and then returns
    /// on [`OwnPress::ends_the_press`].
    ///
    /// **A press on the `⌄` of a peek pins it instead** (owner ruling
    /// 2026-09-23: 「窥视中点按钮=钉住」). The rule above is "再点即收", and it
    /// now holds for a pinned menu only: a menu a rest raised is closed by the
    /// hand leaving, and a press on its button is the hand asking to keep it.
    /// The gate's pin is the one fact that tells the two apart.
    pub(in crate::runtime) fn press_on_its_own_trigger(
        &mut self,
        popup: Popup,
        position: PhysicalPosition<f64>,
    ) -> OwnPress {
        let raised = self.popup_trigger(popup);
        let pressed = self.popover_trigger_at(position);
        let verdict = press_pins_a_peek(
            press_spends_itself_closing(raised, pressed),
            self.chevron_menu_up(popup),
        );
        if verdict.ends_the_press() {
            // **A press on a button is a button press wherever it is answered**
            // (`.files-foot`'s rule). The trigger's own arm breaks these two
            // chains on its way past and is not reached now, so the break is
            // made here: two presses on a `⌄` are two button presses and never
            // half a rename of the tab or the row underneath it.
            self.window.tab_clicks.interrupt();
            self.window.files_row_clicks.interrupt();
        }
        if verdict != OwnPress::Elsewhere {
            self.mouse_trace(|| {
                format!(
                    "popover_own_trigger popup={popup:?} verdict={verdict:?} trigger={raised:?}"
                )
            });
        }
        verdict
    }

    /// Drive the peek's two clocks from a pointer that has moved (G84/H112).
    ///
    /// A pinned window is deliberately not on this path at all: it is closed by
    /// `×`, Esc, Dock or its own trigger, and "the pointer went somewhere else"
    /// is not on that list.
    pub(in crate::runtime) fn drive_float_hover(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<()> {
        let hit = self.float_hit_at(position);
        if self.window.float_hover != hit {
            self.window.float_hover = hit;
            self.apply_pointer_cursor();
            if self.refresh_overlay() {
                self.present_chrome_change()?;
            }
        }
        // The clocks below are the *peek*'s alone, and it is asked for by name:
        // with several windows on screen the frame that decides the grace has to
        // be the transient one's, not whichever float is frontmost.
        let scale = self.window.renderer.scale_factor() as f32;
        let Some(frame) = self.window.float.peek().map(|win| win.frame) else {
            return Ok(());
        };
        let reach = float::peek_reach(frame, position.x as f32, position.y as f32, scale);
        // The trigger counts as part of the region, and so does the root menu:
        // the mock-up's own list is `#files-flyout, #root-menu, .tab-files,
        // .pane-files` (3910-3911). Reaching for the thing that summoned it is
        // not leaving it.
        let on_trigger = matches!(
            self.chrome_target_at(position),
            Some(
                seats::ChromeTarget::TabFiles(_)
                    | seats::ChromeTarget::PaneFiles(_)
                    | seats::ChromeTarget::FilesRoot(_)
            )
        ) || self.pointer_is_on_the_peeks_reference(position)
            || self.pointer_is_in_the_peeks_own_glance(position);
        if reach.inside || on_trigger {
            self.window.float.hold();
        } else {
            self.window.float.release(reach.off_left, Instant::now());
        }
        Ok(())
    }

    /// A press inside the float. Returns whether the float consumed it.
    ///
    /// **Nothing is captured until the gesture is committed to** (G92): a press
    /// on `DOCK`, on `×`, on the foot or on a row must reach its own handler, so
    /// only the bare header and the grip start a drag. The mock-up captured the
    /// pointer on every press inside the window and paid for it — the release was
    /// retargeted to the window, so `×` and `DOCK` never saw a click at all.
    fn press_float(&mut self, position: PhysicalPosition<f64>) -> Result<bool> {
        let Some((id, part)) = self.float_hit_at(position) else {
            return Ok(false);
        };
        // **A press anywhere inside a window brings it to the front** (user
        // ruling 2026-08-12, rule ⑤), before the part is acted on and whatever
        // that part turns out to be. It is what every stacking window manager
        // does and the only thing that makes a buried window reachable — and the
        // raise is a frame debt, so it is paid here rather than left for whatever
        // the branch below happens to repaint.
        if self.window.float.raise(id) && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        // Which tenant is in this window, asked once: the three parts below whose
        // verb differs by tenant all read the same answer, and asking three times
        // is three chances for them to disagree about one window.
        let holds_a_buffer = self
            .window
            .float
            .live(id)
            .is_some_and(|win| win.preview().is_some());
        match part {
            float::FloatPart::Close => {
                self.dismiss_float(id)?;
            }
            float::FloatPart::Dock if holds_a_buffer => self.dock_preview_float(id)?,
            float::FloatPart::Dock => self.dock_float(id)?,
            // The foot names what the window is showing, so it reveals what the
            // window is showing: a tree's root folder, a buffer's own file.
            float::FloatPart::Foot if holds_a_buffer => self.reveal_float_file(id)?,
            float::FloatPart::Foot => self.reveal_float_root(id)?,
            float::FloatPart::Save => self.save_preview_on(PreviewSurface::Float(id))?,
            float::FloatPart::Flip => self.flip_preview_source_on(PreviewSurface::Float(id))?,
            // **The news pill is not a part of this chassis** (owner's ruling
            // 2026-09-12). It floats inside the body rather than standing in a
            // row of its own, so there is nothing for `float_hit` to name — and
            // a press on `Reload` still reaches `press_notice` first, because
            // that door is asked above the chrome router entirely
            // (`mouse_input`) off the very rectangle the pill was drawn in. One
            // hit test for one piece of furniture, so `Reload` in a window and
            // `Reload` in a pane are the same press of the same button.
            // **The one way out of a file this window cannot show** (§7.39), the
            // docked card's own verb (`ChromeTarget::PreviewOpenButton`) one
            // surface over. It breaks a click chain for `.files-foot`'s reason: a
            // chain of clicks on a button is a chain of button presses.
            float::FloatPart::CardButton => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.open_preview_externally_on(PreviewSurface::Float(id))?;
            }
            // **A row of whichever page this window is on.** A Git row is not a
            // drag source and never was — the docked page's rows are not either
            // (P150 delegates the *tree's* rows on both hosts) — so the drag arm
            // is the tree's alone.
            float::FloatPart::Row(index) if self.float_shows_git_page(id) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_float_git_row(id, index)?;
            }
            float::FloatPart::GitAct { index, act } => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_float_git_act(id, index, act)?;
            }
            // **The graph's three, through the docked graph's own three doors.**
            // A press on a window's commit graph is a press on that graph — the
            // surface it names is this window's, and nothing below the door
            // knows or needs to know which host it came from. Each breaks a
            // click chain for `.files-foot`'s reason: a chain of clicks on a
            // list or a button is not the beginning of a gesture elsewhere.
            float::FloatPart::GraphRow(index) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_graph_row(PreviewSurface::Float(id), index)?;
            }
            float::FloatPart::GraphTool(tool) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_graph_tool(PreviewSurface::Float(id), tool)?;
                // A press in the search field puts the caret there too (0.4.9 plan row 180).
                if matches!(tool, crate::git_graph::GraphTool::Search) {
                    self.press_graph_search(PreviewSurface::Float(id), position)?;
                }
            }
            float::FloatPart::GraphDetail { part, .. } => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_graph_detail(PreviewSurface::Float(id), part)?;
            }
            float::FloatPart::Row(index) => {
                // The float's rows are drag sources on the same terms the
                // column's are — P150's "delegated on both hosts".
                self.arm_row_press(RowHost::Float(id), index, position);
                self.press_float_row(id, index)?;
            }
            float::FloatPart::Head => {
                let frame = self
                    .window
                    .float
                    .live(id)
                    .map(|win| win.frame)
                    .unwrap_or_default();
                let grab = [position.x as f32 - frame[0], position.y as f32 - frame[1]];
                if self.window.float.is_pinned(id) {
                    // A window that is already yours is picked up on the press:
                    // there is nothing left to decide.
                    self.latch_float_drag(FloatDrag {
                        win: id,
                        kind: FloatDragKind::Move { grab },
                    });
                } else {
                    // A peek is a moment, and a moment cannot be picked up — yet.
                    // **User ruling 2026-08-12**: dragging its header is how you
                    // say "this one I am keeping", so the press waits at the
                    // latch, and the six pixels that would begin any other drag
                    // promote this window and carry it in the same gesture. Held
                    // still and released, it is the press it always was and means
                    // nothing at all.
                    //
                    // The offset is taken here, at the press, so the promotion
                    // does not move the window under the hand — see
                    // [`FloatHeadPress`].
                    self.latch_float_head_press(FloatHeadPress::armed(id, position, frame));
                }
            }
            float::FloatPart::Grip => {
                if self.window.float.is_pinned(id) {
                    self.latch_float_drag(FloatDrag {
                        win: id,
                        kind: FloatDragKind::Resize,
                    });
                }
            }
            // A buffer's body is an edit surface: the press puts the caret where
            // the pointer is and arms the drag that selects, exactly as it does
            // in a docked pane.
            //
            // **And its furniture answers before its content, in the docked
            // pane's own order** (user ruling, 2026-08-14): the body's vertical
            // bar rides over the whole document, a wide block's bar rides over
            // that block, and the caret is what is left underneath both. The
            // docked pane states this order in `chrome_mouse_input`; a float
            // cannot borrow that statement, because a press inside a window is
            // claimed *here* — `press_float` is asked before the chrome router
            // ever runs, which is what makes a window opaque to the layout
            // beneath it. So the order is restated, and a bar drawn on a float
            // is a bar a hand can take.
            float::FloatPart::Body if holds_a_buffer => {
                // **A player standing on the picture answers before anything
                // underneath it** (route B slice ②; §7.44 ①, found by
                // photographing the machine 2026-08-28).
                //
                // `press_video_at` states this order for the docked pane, in
                // `chrome_mouse_input` — and a float cannot borrow that
                // statement for the same reason the two bars below cannot: a
                // press inside a window is claimed *here*, above the chrome
                // router, which is what makes a window opaque to the layout
                // beneath it. Left unsaid, a float drew a play disc that lit
                // under the pointer and did nothing when it was pressed, and a
                // control bar no hand could reach — one recording on three
                // surfaces with one of the three unable to start it.
                //
                // The *release* half was never missing: a scrubber let go is
                // answered in `chrome_mouse_input`, which a release does reach.
                if self.press_video_at(position)? {
                    return Ok(true);
                }
                // **And a rendered page's words are drawn across on the same
                // terms** (§7.39, user report 2026-08-28: 「浮窗里的 md 选不中」).
                // The docked pane's order, restated here for `press_float`'s own
                // reason (a press inside a window is claimed *here*, above the
                // chrome router): the two bars stand over the document, the edit
                // surface and the rendered page are alternatives underneath them —
                // a buffer shows its source or its render, never both — and
                // `press_preview_text` is the render's half, reached through the
                // same `preview_surface_at` the docked press uses, so a document
                // in a float selects exactly as it does in a pane and shares one
                // `preview_select` model. A source buffer's `press_preview_body`
                // answers first and a rendered one falls through to it.
                //
                // **Through the docked pane's own ladder, not a restatement of
                // it** (0.4.4 ticket 42): the restatement had left the picture
                // out, so a zoomed picture in a window could be neither panned
                // nor double-clicked. [`PreviewBodyRung`] is the one list.
                self.press_preview_body_ladder(position)?;
            }
            // **The row under the head, on the window that grew one** (§7.7 ⑩
            // 欠账). Through the docked row's own ladder and the docked row's own
            // verbs: what a press on this band does is a property of the band,
            // and a window is not a different kind of surface for it to mean
            // something else on.
            float::FloatPart::Rail(part) => {
                self.press_preview_rail(PreviewSurface::Float(id), part)?;
            }
            // The body away from any row: a press lands on the window and goes no
            // further, which is what makes a float opaque to the layout beneath.
            float::FloatPart::Body => {}
        }
        // One place for every branch: two of them put a gesture in the hand and
        // two of them take the whole window away, and in both directions the
        // shape the pointer is wearing was decided by what just changed.
        self.apply_pointer_cursor();
        Ok(true)
    }

    /// **A press on a preview's body, up [`PreviewBodyRung::LADDER`]** — the
    /// rung that took it, or `None` when no rung did (0.4.4 ticket 42).
    ///
    /// The one statement of the order a docked pane's body and a float's body
    /// share; `chrome_mouse_input` and [`Self::press_float`] both walk it, so
    /// the two cannot differ again. Every rung finds its surface through
    /// `preview_surface_at` (or the bar walks beside it), which asks floats
    /// before docked seats, so the same list serves both hosts.
    fn press_preview_body_ladder(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<Option<PreviewBodyRung>> {
        for rung in PreviewBodyRung::LADDER {
            let taken = match rung {
                PreviewBodyRung::VideoPicture => {
                    self.press_video_picture([position.x as f32, position.y as f32])?
                }
                PreviewBodyRung::BodyThumb => self.press_preview_body_thumb(position)?,
                PreviewBodyRung::BlockThumb => self.press_preview_block_thumb(position)?,
                PreviewBodyRung::Picture => self.press_preview_image(position)?,
                PreviewBodyRung::EditSurface => self.press_preview_body(position)?,
                PreviewBodyRung::RenderedText => self.press_preview_text(position)?,
            };
            if taken {
                return Ok(Some(rung));
            }
        }
        Ok(None)
    }

    /// A press on one row of the float's tree.
    ///
    /// The docked column's own two verbs (C155): a directory folds or unfolds and
    /// the tree is redrawn; a file is merely selected, and **selecting must not
    /// rebuild the list** — a row node swapped between two clicks is how the
    /// double-click that opens a preview goes silently missing.
    fn press_float_row(&mut self, id: float::FloatId, index: usize) -> Result<()> {
        let motion = self.app.motion;
        let Some(win) = self.window.float.live_mut(id) else {
            return Ok(());
        };
        let epoch = win.epoch;
        let Some(files) = win.files_mut() else {
            return Ok(());
        };
        let rows = files::tree_view(&files.files, &files.cache).rows;
        let Some(row) = rows.get(index) else {
            return Ok(());
        };
        let key = row.key.clone();
        let kind = row.kind;
        let root = files.files.root.clone();
        // The same press as a docked column's (`press_files_node`), because a
        // click is a *toggle* and not a keystroke. This used to be spelled as
        // `TreeCommand::Right`-then-`Left` — but Right on an already-open
        // directory means "select the next row" (the keyboard's own semantics),
        // so the Left that followed acted on the *child* and an open folder
        // could never be shut from a float (user-reported 2026-08-12).
        let opening = press_files_node(&mut files.files, &key, kind);
        if matches!(kind, files::RowKind::Directory { .. }) {
            files.cache.turn_row(&key, opening, Instant::now(), motion);
        }
        if opening {
            // Unfolding is a refresh as well as a disclosure — the kernel says
            // nothing about a folded folder, because `files_watch` dropped its
            // handle with the row — so an opened directory is re-asked exactly
            // as a column's is.
            let request = files::DirRequest {
                window: self.window_id(),
                host: files::FilesHost::Float(epoch),
                path: files::full_path(&root, &key),
                key: key.clone(),
            };
            if !self.app.files_worker.request(request) {
                self.disable_files_worker();
            }
        }
        // K156 on a floating tree too (user report, 2026-08-16): the second
        // press on one file row opens it, on the same counter and the same
        // interval as a column's, keyed by this window.
        //
        // **A folder is still not counted here**, and this is the one place the
        // float and the column now differ. The 2026-08-19 ruling is written
        // about a *column*'s root — "that folder becomes this column's new root,
        // replacing it" — and a float is not a column; it is a window opened at
        // one place, with a foot that says which place. Reading the ruling onto
        // it would be deciding what a float's root means, which nobody has
        // decided, so a folder press here breaks the chain exactly as it did.
        let activating = matches!(kind, files::RowKind::File)
            && self
                .window
                .files_row_clicks
                .register(RowHost::Float(id), &key, Instant::now())
                == TabClick::Double;
        if !matches!(kind, files::RowKind::File) {
            self.window.files_row_clicks.interrupt();
        }
        if activating && let RowActivation::Preview(path) = files_row_activation(&root, &key) {
            self.open_preview(path)?;
        }
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// A press on a peek's header has travelled: keep the window, and carry it
    /// (user ruling 2026-08-12).
    ///
    /// The whole of the gesture's second half, and it deliberately does not move
    /// anything: it promotes and hands the *same* pointer position on to
    /// [`Self::drive_float_drag`], which runs immediately after it in
    /// `cursor_moved`. Doing the first step of the move here as well would mean
    /// two functions that both know how a float follows a pointer, and the one
    /// that ran once per gesture would be the one nobody noticed drifting.
    ///
    /// **The frame does not change on this frame.** Promotion is a change of
    /// *mode*; `promote` is in-place by construction (G91), the grab offset was
    /// measured at the press, and the clamp that could have moved it —
    /// `resize_float_to_content`'s `height: auto` — is switched off by the very
    /// drag step that follows, before any tick can run it.
    fn promote_float_head_press(&mut self, position: PhysicalPosition<f64>) {
        let scale = self.window.renderer.scale_factor();
        let Some(press) = self.held_float_head_press_mut() else {
            return;
        };
        let Some(carry) = press.promoted(position, scale) else {
            return;
        };
        let pressed = press.win;
        self.drop_float_head_press();
        // A peek that stopped being live while the button was down — dismissed by
        // Esc, wiped by a viewport change, *or replaced by another trigger's* —
        // has nothing this gesture may promote, and the press dies with it rather
        // than keeping a window it was never aimed at.
        if self.window.float.peek_id() != Some(pressed) {
            return;
        }
        let Some(win) = self.window.float.promote() else {
            return;
        };
        // The window keeps its identity across the promotion, so the carry that
        // follows is aimed at the very window the press began on.
        self.latch_float_drag(FloatDrag { win, kind: carry });
        // The hand closes on it the instant it becomes carryable, rather than at
        // the next move: this *is* the move, and a frame of open palm over a
        // window already travelling would be the cursor disagreeing with the
        // gesture.
        self.apply_pointer_cursor();
    }

    /// Move or resize the float under a dragged pointer. Returns whether it owned
    /// the event.
    fn drive_float_drag(&mut self, position: PhysicalPosition<f64>) -> Result<bool> {
        let Some(drag) = self.held_float_drag().copied() else {
            return Ok(false);
        };
        let scale = self.window.renderer.scale_factor() as f32;
        let viewport = self.float_viewport();
        let pointer = [position.x as f32, position.y as f32];
        let Some(win) = self.window.float.live_mut(drag.win) else {
            self.drop_float_drag();
            return Ok(false);
        };
        // The grip's floors are the tenant's — a tree is useless below 200×150, a
        // buffer below 260×200 — and the whole dimension set is asked once, at
        // the door, exactly as `FloatSizing` was built for.
        let sizing = float_sizing_of(win);
        win.frame = match drag.kind {
            FloatDragKind::Move { grab } => {
                float::float_dragged_to(win.frame, pointer, grab, viewport, scale)
            }
            FloatDragKind::Resize => {
                float::float_resized_to(win.frame, pointer, viewport, scale, sizing)
            }
        };
        // A hand on the window ends `height: auto`: from here the size and the
        // place are the user's answer, and rows arriving later do not get to
        // move a window somebody has put somewhere.
        win.self_sizing = false;
        // **A window under the hand is a body that moved**, and a picture in it
        // has to be re-fitted to the box the next frame will draw — the float's
        // half of what `commit_seat_geometry` does for a pane. The document beside
        // it has always been rebuilt here for free, because a float's document is
        // built into its layer; a picture is filed on the pane and would
        // otherwise stay behind while its window travelled.
        //
        // The quiet boundary is deferred first, and it is the same one a divider
        // drag uses: a resize by the grip changes the fitted extent on every
        // pointer event, and asking the worker for each of them is the resample
        // storm R2 exists to forbid. A *move* changes no extent, so the
        // deferral costs it nothing and the exact raster it already holds is
        // still exact.
        self.defer_preview_resample(Instant::now());
        self.refresh_preview_for_layout();
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// A press on a trigger — the ladder (G91), now only two rungs.
    ///
    /// A peek from *this* trigger → promote it **in place**, keeping the tree you
    /// have already unfolded, because the gesture is called "keep this" and not
    /// "start again". Anything else → [`Self::open_float`], which opens a window.
    ///
    /// **改判 2026-08-12 — the third rung is gone.** It used to be "already pinned
    /// here → this is you asking for it to go", which is the mock-up's
    /// re-click-closes contract (3742-3751) and one of §7.1.2's four closers. With
    /// several windows reachable at once the trigger's meaning changed under it:
    /// it now says "show me this tree", and a control that means *close this one*
    /// when the root happens to be open and *open one* when it does not is a
    /// control nobody can predict. So the trigger has exactly one answer, every
    /// time, and pressing it again gives you another window on that tree — which
    /// is Explorer's answer and, after the same day's second ruling repealed
    /// 同根去重, this product's too (see [`Self::open_float`]). `×`, Esc and Dock
    /// are untouched, so nothing has become unclosable.
    fn press_float_trigger(&mut self, trigger: float::FloatTrigger) -> Result<()> {
        if self
            .window
            .float
            .peek()
            .is_some_and(|win| win.origin == Some(trigger))
        {
            self.window.float.promote();
            self.refresh_chrome();
            return self.present_chrome_change();
        }
        self.open_float(trigger, float::FloatMode::Pinned)
    }

    /// **Whether a float stands over this point** — the Z-order gate
    /// [`Self::pane_hit_context`] reads before it resolves a pane (§7.39, user
    /// report 2026-08-28).
    ///
    /// The whole frame of every *drawn* float: a pinned window, a transient peek,
    /// and one in mid-drag alike, because all three are in `drawn` and all three
    /// cover what is under them. The frame is risen exactly as it is painted, so
    /// the rectangle the pointer is tested against is the one on the glass rather
    /// than the one the window is settling towards. The card a covered reference
    /// had already raised is retired by the ordinary door the moment this begins
    /// answering for the point — the pointer entering the window reads as the
    /// pointer leaving the reference (P149).
    ///
    /// A float's own body answers for itself through `float_hit_at` and
    /// `web_page_at`, neither of which comes through here; this is only about the
    /// panes underneath.
    pub(in crate::runtime) fn pointer_over_a_float(&self, position: PhysicalPosition<f64>) -> bool {
        let scale = self.window.renderer.scale_factor() as f32;
        let now = Instant::now();
        let (x, y) = (position.x as f32, position.y as f32);
        self.window.float.drawn().any(|win| {
            let frame = risen_frame(win.frame, self.float_fade_of(win, now, scale));
            x >= frame[0] && x < frame[2] && y >= frame[1] && y < frame[3]
        })
    }

    /// [`Self::ask_the_worker_about_a_link_target`] for whatever link the pointer is standing on
    /// right now, resolved from the pane it is standing in (closure review B-1).
    ///
    /// The door for the two gestures that carry no hit of their own: the hand-over modifier going
    /// down, and a frame redrawn under a pointer that has not moved. Answers nothing and costs one
    /// hit test plus one map lookup when the pointer is over a link, and one hit test when it is
    /// not.
    pub(crate) fn ask_about_the_link_under_the_pointer(&mut self) {
        let Some((seat, hit)) = self.pane_frame_hit() else {
            return;
        };
        let Some(uri) = self
            .pane_frame(seat)
            .and_then(|frame| frame.hyperlink_at(hit.row, hit.column))
            .map(|hyperlink| hyperlink.uri)
        else {
            return;
        };
        self.ask_the_worker_about_a_link_target(seat, &uri);
    }

    fn forwarded_mouse_hit(&self) -> Option<bt_render::GridHit> {
        let (seat, position, frame) = self.pane_hit_context()?;
        let hit = self
            .pane_frame_metrics(seat)?
            .hit_test_frame(frame, position.x, position.y)?;
        Some(live_viewport_mouse_hit(frame, hit))
    }

    /// The forwarded cell under the pointer, refused unless the pointer is in
    /// the pane whose child is about to be told about it.
    ///
    /// [`Self::forwarded_mouse_hit`] answers "where is the pointer", which is
    /// the whole question for a press — the press is what put the pointer's pane
    /// on the receiving end. A wheel notch picks its pane first, on its own
    /// rules, and only then asks for coordinates; the guard is what keeps those
    /// two answers from being about different panes.
    fn forwarded_mouse_hit_in(&self, seat: SeatId) -> Option<bt_render::GridHit> {
        let (hit_seat, position, frame) = self.pane_hit_context()?;
        if hit_seat != seat {
            return None;
        }
        let hit = self
            .pane_frame_metrics(seat)?
            .hit_test_frame(frame, position.x, position.y)?;
        Some(live_viewport_mouse_hit(frame, hit))
    }

    /// Whether the cell a press landed on carries a target this window has verified for itself
    /// — the question [`press_belongs_to_the_window`] asks of the grid (ticket #59).
    ///
    /// One reading of two lists, in the order their verbs are spent: an image reference first
    /// because it is the one that must have been *opened* to count, then the OSC 8 span. Both are
    /// asked of the pane the pointer is standing in and of the frame that pane last drew, which is
    /// the same frame [`Runtime::begin_local_selection`] will read a moment later — so a press that
    /// this says is ours cannot then find nothing to do.
    fn pressed_cell_target(&self, hit: bt_render::GridHit) -> PressedCellTarget {
        if self.local_image_path_hit(hit).is_some() || self.hyperlink_hit(hit).is_some() {
            PressedCellTarget::Ours
        } else {
            PressedCellTarget::Ordinary
        }
    }

    pub(in crate::runtime) fn activate_hyperlink_hover_if_due(
        &mut self,
        now: Instant,
    ) -> Result<()> {
        // The **ledger** is read here, on the settle, and the settle happens once per link —
        // [`HyperlinkHover::activate_if_due`]'s own note. It is the same question
        // [`Self::activate_hyperlink`] asks on the press, so the sentence the reader is shown and
        // the door the press opens are one answer read twice. Neither asks a disk (audit 3 C-2).
        let namespace = self.hovered_pane_path_namespace();
        let namer = bt_transcript::paths::PathNamer::Pane(&namespace);
        // Lifted out of the window for the length of the call so that the ledger — which lives in
        // a pane of the same window — can be read while the hover itself is being written. The
        // hover is `Default`, and nothing between these two lines can observe the gap.
        let mut hover = std::mem::take(&mut self.window.hyperlink_hover);
        let settled =
            hover.activate_if_due(now, namer, &|path| self.hovered_pane_path_verdict(path));
        self.window.hyperlink_hover = hover;
        if settled {
            self.repaint_hovered_pane()?;
        }
        Ok(())
    }

    pub(crate) fn pointer_left(&mut self) -> Result<()> {
        // The page hears it too, and hears it as a move to somewhere it is not:
        // the engine refuses a `LEAVE` outright (`w0p-evidence.md` gate 3), so a
        // point far outside the rectangle is what says the hand has gone.
        if self.window.web_pointer_inside {
            self.window.web_pointer_inside = false;
            self.window.web_cursor = None;
            let pages: Vec<LeafId> = self.window.web.keys().copied().collect();
            for leaf in pages {
                self.send_to_web_page(
                    leaf,
                    bt_platform::WebMouseEvent::Move,
                    PhysicalPosition::new(-1.0, -1.0),
                );
            }
        }
        self.window.pointer_position = None;
        // **Both `⌄` clocks, told the pointer is nowhere** (user report,
        // 2026-08-21) — through the same function every pointer move goes
        // through, handed the same `None` the field above now holds, so the two
        // doors cannot come to two different answers about where a hand that has
        // left is. Owed here for `drive_rail_zone`'s reason one line down and
        // more sharply: the band this window is most often left *for* is the
        // title bar's own drag strip, which is `HTCAPTION` and therefore sends
        // no motion at all, so without this the menu a `⌄` opened would stand
        // over the terminal until something else took it down. The grace is not
        // skipped — a hand that clips the corner of the bar on its way back to
        // the menu is inside 150ms and keeps it.
        self.observe_chevrons(None, Instant::now());
        // R2: a pointer that has left the window is not in the rail, and the rail
        // has to be told — nothing else will move the pointer again to tell it,
        // so an open panel would simply stay open over the terminal forever.
        self.drive_rail_zone(None);
        // And the command marks rail, for the identical reason one line up: a
        // crest still lit after the pointer has left the window is a tick
        // claiming to be under a hand that is not there.
        self.drive_command_rail_hover(None)?;
        // And the capsule's own controls, for the identical reason: a toggle
        // still lit after the pointer has left the window is a button claiming
        // to be under a hand that is not there.
        self.drive_search_hover(None)?;
        // And the strip's, for the identical reason.
        self.drive_notice_hover(None)?;
        // And a picture's side button: a focused pane keeps its two buttons
        // after the hand has gone, and neither may stay lit for a hand that is
        // not there.
        self.note_preview_neighbour_hover(None)?;
        // Deliberately *not* a drag cancel, and the reason is measurable rather
        // than stylistic: winit takes the Win32 mouse capture on button-down
        // (`capture_mouse`, its `WM_LBUTTONDOWN` arm), so a held drag keeps
        // receiving motion outside the window and is guaranteed its own
        // button-up. `CursorLeft` here means the pointer crossed the client
        // rect, which during a drag is an ordinary thing to do — the tab strip
        // runs to the window's top edge — and cancelling on it would throw a
        // reorder away for a pixel of overshoot. K129's real cancel is capture
        // loss, and the only capture loss winit surfaces is losing the window.
        // The overlay's own hover goes with it: a `×` still lit after the
        // pointer has left the window is a button claiming to be under a
        // pointer that is not there.
        let settings_hover_cleared = self.window.settings.set_hover(None);
        // **And the pane the hand was standing in, not only the control it was
        // on** (user report with two screenshots, 2026-08-24). The two are
        // separate channels on purpose — [`seats::ChromePointer::pane_hover`]
        // says why — and every pane head's hover run hangs off the second: the
        // `×`, the `⌄` and the folder on a terminal head, and on a page's head
        // the rule, `</>`, the pop-out and the lock. Taking `hover` alone left
        // that whole run lit over a window nobody was pointing at, which is the
        // very sentence the three comments above this one refuse for the `×`.
        // It is loudest during a **resize**: the border being dragged is
        // non-client, so the hand has left for the length of the gesture, and
        // the run therefore looked as though it came and went with the window's
        // width. One door clears both, so they cannot drift apart again.
        if (self.window.seat_pointer.left_the_window() || settings_hover_cleared)
            && self.refresh_chrome()
        {
            self.present_chrome_change()?;
        }
        self.dismiss_peek()?;
        let hyperlink_changed = self.window.hyperlink_hover.clear();
        // **And the band the pointer was on, at once** (owner's ruling
        // 2026-09-18: 「为什么不能和其它 hover 保持一致」). A pointer that has
        // left the window has left the band, and every other hover on the two
        // lines above this one — the run a pane head wears, the `×` on a tab,
        // the settings row, the underline under a link — is taken on this very
        // door with no clock between. The marks still leave over the ninety
        // milliseconds they arrived on; what is gone is the half-second of
        // waiting before that begins. See [`Self::leave_hovered_math`].
        self.leave_hovered_math(Instant::now(), MathHoverExit::PointerLeft)?;
        // Whatever pane the pointer was standing in is standing in none now, and owes the removal
        // of its marks — which, if it was not the focused one, only a redraw can deliver.
        self.window.hover_pane = None;
        if hyperlink_changed {
            self.repaint_hovered_pane()?;
        }
        // The pointer is gone, so `hovered_image_reference` now answers `None`: any solid underline
        // still on screen must fall back to its resting dots.
        self.refresh_image_reference_underline()?;
        Ok(())
    }

    /// Put a pointer gesture's bytes in **one named pane's** shell.
    ///
    /// [`Self::send_user_input`] writes through the focused-leaf deref, which is
    /// the right shell for a keystroke and the wrong one for a wheel notch: the
    /// notch belongs to the pane under the pointer (user ruling, 2026-08-15),
    /// and a report addressed to the keyboard's pane is a row and a column from
    /// one grid delivered into another. Named seat, one write, no deref.
    ///
    /// No return-to-live half, and not because this path happens not to need one
    /// — because a mouse gesture never has one. Every mouse member of
    /// [`UserInputKind`] answers `returns_view_to_live` with false, so the branch
    /// would be dead code standing where a policy looks like it lives.
    pub(in crate::runtime) fn send_mouse_input_to(
        &mut self,
        seat: SeatId,
        bytes: &[u8],
        context: &'static str,
    ) -> Result<()> {
        // Typing into the stand-in shell is what makes it yours — and a wheel
        // forwarded into a program running there is as much a claim on it as a
        // keystroke. Same sentence as `send_user_input`'s, for the same reason.
        if self.window.placeholder_tab == Some(self.window.tabs[self.window.active_tab].id) {
            self.window.placeholder_tab = None;
        }
        self.pending_keyboard_at = Some(Instant::now());
        let active = self.window.active_tab;
        // No pane, nowhere for the bytes to go: nothing is written, as before.
        self.window.tabs[active]
            .sessions
            .get(&seat)
            .map_or(Ok(()), |TerminalPane { session: leaf, .. }| {
                leaf.write_person_input(bytes, context)
            })
    }

    pub(crate) fn pointer_moved(&mut self, position: PhysicalPosition<f64>) -> Result<()> {
        self.window.pointer_position = Some(position);
        self.window.pointer_last_seen = Some(position);
        // **One resolution of the reference under the pointer, for the three surfaces that ask
        // about it** (audit 3 C-2). Emptied here and filled by the first of them — see
        // [`WindowRuntime::pointer_reference`] for why this line is the whole of its lifetime.
        self.window.pointer_reference.get_mut().take();
        // **And the router walks once for this move** (T-POINTER-CAPTURE R-4).
        self.open_pointer_event(position);
        // **The hosted page, before anything returns**, for the reason the two
        // chevron clocks below are told: a page's own hover ends when the
        // pointer is somewhere else, and every branch under this one consumes
        // the move it would have heard that from.
        self.drive_web_pointer(position);
        // **Both `⌄` clocks, before anything returns** (user ruling, 2026-08-16).
        // A chevron's leave grace is running precisely when the pointer is
        // somewhere else, so it has to be told about moves that every branch
        // below consumes — including the ones inside the menu it opened, which
        // is the state the grace exists to tell apart from having left.
        self.observe_chevrons(Some(position), Instant::now());
        // **And the icon rail's zone, before anything returns** — the third
        // instrument with the argument above, and it is the same argument
        // (user report, 2026-08-23: a pane carried towards another tab found a
        // rail of unlabelled icons and no way to make it open).
        //
        // The zone is *not* a hover. It asks where the pointer is, and where the
        // pointer is stays a fact while something is being carried — so it must
        // not be filed below the branches that own the pointer, all of which
        // return before `update_chrome_hover` and the second asker inside it.
        // A drag is only the loudest of them; a divider, a float and a selection
        // all travel across the left edge too.
        //
        // The mock-up says this by construction rather than by a clause:
        // `evalRailZone` is a `document`-level `pointermove` listener, and
        // neither it nor `railBusy` mentions a drag — so the panel rolls out
        // under a laden hand exactly as it does under an empty one, and
        // `stripEl()` then hands the drop engine the rectangle it grew into.
        // Nothing about the landing needs writing for that: `tab_run` measures
        // the rail as it currently stands, so the rows widen with the panel.
        //
        // Two askers and no second answer: [`Self::drive_rail_zone`] re-aims
        // nothing when the target has not moved, and the one inside
        // `update_chrome_hover` is for that function's *other* callers — the
        // doors where the answer changed with no pointer move at all.
        self.drive_rail_zone(Some(position));
        // **A held scrubber owns the pointer, ahead of everything** (route B
        // slice ②; §7.44 ②) — and outside its own bar, for the reason every
        // drag below is asked outside its own box: a scrub that stopped tracking
        // the moment the hand left a thirty-four pixel strip would make the end
        // of a recording a matter of aim.
        if self.drag_video_bar(position)? {
            return Ok(());
        }
        // A press on a recording's picture is a click until it wanders past the
        // double click's slop (row 38). Told and not consumed: the press is not a
        // drag of anything, so every hover below still hears the move.
        self.travel_video_picture_press([position.x as f32, position.y as f32]);
        // Row 45 — a middle press on a file row crosses the same six pixels and
        // becomes nothing: past them it is no click. Told and not consumed, and
        // told here, above every early return below — a move a toast, the palette
        // or the settings sheet swallowed would otherwise leave the press a click.
        self.travel_files_row_middle(position);
        // And every playing surface is told where the pointer is, before any
        // branch below can consume the move — the bar's reveal is armed by a
        // pointer settling on the picture and its dwell is ended by one that has
        // gone somewhere else, and a seat that only heard about moves nothing
        // else wanted would hold its bar up for ever.
        //
        // **It asks for a frame only for a hand on a bar**, and that is
        // deliberate: what a move elsewhere can change is when the bar is *due*
        // — an intent armed, a dwell restarted — and `strip_animation_work`
        // reads exactly those two through `VideoSeats::bar_deadline` on the
        // turn this move ends. A present forced on every move would be a
        // repaint on every pointer move anywhere in the window for as long as
        // anything is playing. On a bar the scrubber's time stands over the
        // hand (row 41), and a paused recording has no picture coming to draw
        // it there, so that move owes its frame (review round 1, 2026-10-23).
        //
        // **A hand on a surface inside a pane is not on the picture under it**
        // (T-STRIP-HOVER-THROUGH): a pill standing over the bar must not light
        // the bar's controls through it, so the playing surfaces hear that the
        // hand has gone. Asked only while something is playing, so a window
        // with no video pays nothing for it.
        let on_the_picture = self.window.video.iter().next().is_none()
            || self.in_pane_surface_at(position).is_none();
        self.note_video_hover(on_the_picture.then_some(position))?;
        // The glance card's thumb, ahead of everything: it is the topmost thing
        // on the glass, and a gesture in flight is not a hover. It owns the
        // pointer outside the card too — a drag that let go the moment it left
        // a 300px card would make the last line a matter of aim, and the card
        // would dismiss itself out from under the hand that was using it.
        if self.drag_file_peek_thumb(position)? {
            return Ok(());
        }
        // A selection being drawn across the edit surface owns the pointer, and
        // it owns it *outside* its own body too: a drag that stopped extending
        // the moment it left the pane would make selecting the last line a matter
        // of aim. It is asked before every hover below it for the reason a
        // divider drag is — a gesture in flight is not a hover.
        if self.drag_preview_selection(position)? {
            return Ok(());
        }
        // A selection being drawn across one of the window's one-line fields — the open name
        // editor's draft, the find bar, a graph's search, a settings field, the palette's box, a
        // git prompt — on the same terms and outside its own box for the same reason (rows 179
        // and 180).
        if self.drag_field_selection(position)? {
            return Ok(());
        }
        // A selection being drawn across a **rendered** page owns the pointer on
        // exactly those terms, and outside its own body for the same reason.
        if self.drag_preview_text(position)? {
            return Ok(());
        }
        // A picture in hand owns the pointer on exactly the same terms, and
        // outside its own body for the same reason: a pan that stopped the
        // moment the hand crossed the pane's edge would make the last corner of
        // a zoomed screenshot unreachable.
        if self.drag_preview_image(position)? {
            return Ok(());
        }
        // A thumb in hand owns the pointer for the same reason, and outside its
        // own band for the same reason. The body's bar before the block's, the
        // order they are drawn in and the order their presses are taken in.
        if self.drag_preview_body_thumb(position)? {
            return Ok(());
        }
        // A terminal pane's thumb owns the pointer on the same terms and outside
        // its own lane for the same reason: a drag that stopped tracking when
        // the hand wandered eleven pixels inboard would make the far end of a
        // sixty-thousand-line scrollback a matter of aim.
        if self.drag_terminal_thumb(position)? {
            return Ok(());
        }
        // And the foot's mark, on the same terms: a hand that has left the eleven
        // pixels it took hold in is still holding what it took.
        if self.drag_terminal_column_thumb(position)? {
            return Ok(());
        }
        if self.drag_preview_block_thumb(position)? {
            return Ok(());
        }
        // The thumb under the pointer lights up. Asked here rather than among
        // the hovers below because it belongs to the same surface the two
        // gestures above do — and answered `None` while an overlay owns the
        // pointer, so a scrim never leaves a bar lit behind it.
        //
        // **And `None` under a floating window too** (user report 2026-09-12).
        // It is the same sentence the scrim gets and it is asked of the same
        // door: `pointer_target_at` is `None` only where *nothing* on the glass
        // has claimed the point, so a preview window standing over a pane no
        // longer leaves that pane's scrollbar, its link underline or its hex
        // column lit under a hand that is on the window.
        let target = self.pointer_target_at(position);
        let free = !self.a_modal_covers_the_window() && target.is_none();
        self.note_preview_body_hover(free.then_some(position))?;
        // A picture's side buttons light on the same terms, with one difference:
        // they stand on a floating window's picture as well as a docked one's,
        // so a float under the hand is no cover by itself — `preview_neighbour_at`
        // answers only for the float that is on top there, or for a docked pane
        // no float covers. Hover is asked of the move's own position under this
        // gate, like the hovers beside it; moving it behind the router is
        // T-POINTER-CAPTURE cut 8d's.
        let on_a_float =
            !self.a_modal_covers_the_window() && matches!(target, Some(PointerTarget::Float(..)));
        self.note_preview_neighbour_hover(
            (free || on_a_float)
                .then(|| self.preview_neighbour_at(position))
                .flatten(),
        )?;
        // The lane the pointer is in — the fact that lights one pane's mark and
        // holds it on the glass. Answered `None` behind an overlay for the
        // reason the bars above it are: a scrim never leaves a bar lit under it.
        self.note_terminal_thumb_hover(free.then_some(position))?;
        // The foot's mark lights the same way and summons nothing: what is
        // recorded here only changes the ink of a mark that is already drawn.
        self.note_terminal_column_hover(free.then_some(position))?;
        self.note_preview_block_hover(free.then_some(position))?;
        self.note_preview_link_hover(free.then_some(position))?;
        self.note_preview_hex_hover(free.then_some(position));
        // The overlay owns the pointer the way it owns the next click: no chrome
        // hover, no divider, no hyperlink, no peek settle behind the scrim.
        // The invitation takes the pointer outright, scrim included, in the
        // order it is drawn: under the gate, over the dialog.
        // The first-run card first, in the order it is drawn.
        if let Some(layout) = self.first_run_layout() {
            let over = first_run::hit(&layout, position.x, position.y);
            if self.window.first_run.set_hover(Some(over)) && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            // **The one overlay that does talk about itself.** Every other
            // modal here answers `None` because it has nothing under the
            // pointer worth a second box; this card's rows each carry the
            // sentence that says which of the reader's files a switch writes,
            // and that sentence lives in the window's own `.tip`.
            let anchor = self.tooltip_anchor_at(position);
            self.note_tooltip(anchor)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // The multi-line paste card, in the order it is drawn: it takes the pointer outright,
        // scrim included (0.4.4 ticket 02).
        if let Some(layout) = self.paste_card_layout() {
            let over = Some(restore::paste_card_hit(&layout, position.x, position.y));
            if self.window.paste_card_hover != over {
                self.window.paste_card_hover = over;
                if self.refresh_overlay() {
                    self.present_chrome_change()?;
                }
            }
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // The update card, in the order it is drawn (0.4.6 U-19): it takes the pointer outright,
        // beside its box as well as on it, and draws no scrim.
        if let Some(layout) = self.update_card_layout() {
            let over = Some(restore::update_card_hit(&layout, position.x, position.y));
            if self.window.update_card.set_hover(over) && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // The uninstaller's confirmation card (T-UNINSTALL-UX), over the settings dialog: it takes
        // the pointer outright, as the update card does.
        if self.hover_uninstall_card(position.x, position.y)? {
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // The copy-back card (0.4.10 plan row 68d): it takes the pointer outright, as the update
        // card does.
        if self.hover_copy_back_card(position.x, position.y)? {
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        if settings::geometry::pointer_moved(self, position.x, position.y)? {
            return Ok(());
        }
        // The quit card takes the pointer outright, scrim and all, in the order
        // it is drawn.
        if let Some(layout) = self.quit_card_layout() {
            let over = restore::quit_hit(&layout, position.x, position.y);
            let moved = self
                .app
                .quit
                .as_mut()
                .is_some_and(|quit| quit.set_hover(Some(over)));
            if moved && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // The gate takes the pointer outright, on its scrim as well as on its box.
        if let Some(layout) = self.dirty_gate_layout() {
            let over = restore::gate_hit(&layout, position.x, position.y);
            if self.window.dirty_gate.set_hover(Some(over)) && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // The restore card takes the pointer outright, beside its box as well as on it (0.4.5
        // ticket 57, owner's ruling 2026-09-25): over its box the buttons light up, and nothing
        // under it is hovered.
        if let Some(layout) = self.restore_layout() {
            let over = restore::hit(&layout, position.x, position.y);
            if self.window.restore_prompt.set_hover(over) && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // **A hand on a notice holds its clock** (user ruling, 2026-08-16), and
        // lights the `×` it is reaching for. Asked unconditionally, because
        // *leaving* a card is what starts its clock again and that happens
        // wherever the pointer goes next; the answer is then whether the card
        // also owns this hover, in which case nothing below it hears about the
        // pointer at all — a card is a surface, and the rows under it are not
        // being pointed at.
        if self.drive_toast_hover(position)? {
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // The picker is not modal, so it takes the pointer only where it is: over
        // its own box the rows answer, and everywhere else the window carries on.
        if let Some(layout) = self.profile_menu_layout() {
            let over = profiles::hit(
                &layout,
                &self.app.profile_programs,
                self.app.recent.entries(),
                position.x,
                position.y,
            );
            if self.window.profile_menu.set_hover(over.flatten()) && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            if over.is_some() {
                // **The picker's own rows may speak, and only they.** This
                // branch returns before the tip is noted further down, which was
                // right for as long as a menu row had nothing to say; now a
                // greyed profile explains its grey and a Recent row carries the
                // path its caption cropped, so the tip has to be answered here or
                // the anchors would be registered and never reached.
                //
                // Filtered rather than taken as it comes: a popup covers what is
                // under it, and `tooltip_anchor_at` would otherwise hand back a
                // tab's tip for a point over the menu's own body, printing a tip
                // about something the pointer cannot see.
                let anchor = self.tooltip_anchor_at(position).filter(|(anchor, _)| {
                    matches!(anchor, tooltip::TooltipAnchorId::ProfileRow(_))
                });
                self.note_tooltip(anchor)?;
                self.update_chrome_hover_target(None)?;
                return Ok(());
            }
        }
        // The root menu takes the pointer the same way and on the same terms.
        if let Some(layout) = self.root_menu_layout() {
            let over = profiles::root_menu_hit(&layout, position.x, position.y);
            if self.window.root_menu.set_hover(over.flatten()) && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            if over.is_some() {
                let anchor = self
                    .tooltip_anchor_at(position)
                    .filter(|(anchor, _)| matches!(anchor, tooltip::TooltipAnchorId::RootRow(_)));
                self.note_tooltip(anchor)?;
                self.update_chrome_hover_target(None)?;
                return Ok(());
            }
        }
        // And the preview's switcher, on the same terms as the root menu beside
        // it: it is the same popup with a different list in it.
        if let Some(seat) = self.preview_menu_seat()
            && let Some(layout) = self.preview_menu_layout()
        {
            let items = self.preview_menu_items(seat);
            let over = profiles::preview_menu_hit(&layout, &items, position.x, position.y);
            if self.window.preview_menu.set_hover(over.flatten()) && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            if over.is_some() {
                self.note_tooltip(None)?;
                self.update_chrome_hover_target(None)?;
                return Ok(());
            }
        }
        // And the file menu the same way again, above both — it is drawn above
        // both. Leaving it *without* clearing the hover would be wrong for the
        // opposite reason to the two above: this is the one menu a keyboard can
        // walk, and a row lit by a key press must not be un-lit by a pointer
        // that merely happens to be resting somewhere else.
        if let Some(layout) = self.file_menu_layout() {
            let over = profiles::file_menu_hit(&layout, position.x, position.y);
            if let Some(row) = over
                && let Some(menu) = self.window.file_menu.as_mut()
                && menu.hover != row
            {
                menu.hover = row;
                if self.refresh_overlay() {
                    self.present_chrome_change()?;
                }
            }
            if over.is_some() {
                self.note_tooltip(None)?;
                self.update_chrome_hover_target(None)?;
                return Ok(());
            }
        }
        // And the git context menu, the same three lines again — and with the
        // same care about a row lit by a key: a keyboard walk must not be undone
        // by a pointer that merely happens to be resting somewhere else.
        if let Some(layout) = self.git_menu_layout() {
            let over = profiles::git_menu_hit(&layout, position.x, position.y);
            if let Some(row) = over
                && let Some(menu) = self.window.git_menu.as_mut()
                && menu.hover != row
            {
                menu.hover = row;
                if self.refresh_overlay() {
                    self.present_chrome_change()?;
                }
            }
            if over.is_some() {
                self.note_tooltip(None)?;
                self.update_chrome_hover_target(None)?;
                return Ok(());
            }
        }
        // And the terminal's own menu — its own function since §7.1.6i's floor
        // gave it a child, for the reason the pane menu's is one: what the
        // highlight does when the pointer leaves a row stops being "the new row
        // takes it" the moment there is a second surface to be on the way to.
        // The one line it keeps from the three it used to be: a row that cannot
        // answer is not hovered, so a pointer over a greyed `Copy` puts the
        // highlight out rather than leaving it on the row the hand has left.
        if self.drive_term_menu_hover(position)? {
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // And the graph's branch filter, the same three lines a third time.
        if let Some(layout) = self.graph_filter_menu_layout() {
            let over = profiles::git_filter_menu_hit(&layout, position.x, position.y);
            if let Some(row) = over.clone()
                && let Some(menu) = self.window.graph_filter_menu.as_mut()
                && menu.hover != row
            {
                menu.hover = row;
                if self.refresh_overlay() {
                    self.present_chrome_change()?;
                }
            }
            if over.is_some() {
                self.note_tooltip(None)?;
                self.update_chrome_hover_target(None)?;
                return Ok(());
            }
        }
        // And a recording's speed list (row 23), the same three lines a fourth
        // time: the row under the hand is lit, and the list's own padding keeps
        // the hand from what is under it.
        if let Some(surface) = self.video_rate_menu_surface()
            && let Some(layout) = self.video_rate_menu_layout()
        {
            let over = profiles::rate_list_hit(&layout, position.x, position.y);
            if let Some(row) = over
                && let Some(seat) = self.window.video.get_mut(surface)
                && seat.light_rate_row(row)
                && self.refresh_overlay()
            {
                self.present_chrome_change()?;
            }
            if over.is_some() {
                self.note_tooltip(None)?;
                self.update_chrome_hover_target(None)?;
                return Ok(());
            }
        }
        // And the pane head's menu on the same level. Its own function rather
        // than the file menu's three lines a fourth time, because this is the
        // one popup in the window with a *child*: what the highlight does when
        // the pointer leaves a row is no longer "the new row takes it" but "the
        // new row takes it unless the hand is on its way to the submenu", which
        // is the safety triangle and is not three lines.
        if self.drive_pane_menu_hover(position)? {
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // And a tab's own menu (丙2), on the same level and by the same
        // argument: it is the fourth popup here with a *child*, so what the
        // highlight does when the pointer leaves a row is "the new row takes it
        // unless the hand is on its way to the window list".
        if self.drive_tab_menu_hover(position)? {
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // **And the palette** (DESIGN.md §7.55), which needs none of the above
        // machinery because it has no child and no safety triangle: the pointer
        // moves the selection and that is the whole of it.
        if self.drive_palette_hover(position)? {
            self.note_tooltip(None)?;
            self.update_chrome_hover_target(None)?;
            return Ok(());
        }
        // A peek's header, pressed and now travelling: the window is kept and the
        // same gesture becomes the carry (user ruling 2026-08-12). Immediately
        // above the drag it turns into, so the promotion and the first step of the
        // move land on one pointer event and the window never sits still for a
        // frame wondering what it is.
        self.promote_float_head_press(position);
        // **And the glance card's head, on the same six pixels** (user ruling
        // 2026-08-27, §7.29). Beside its twin rather than up beside the card's
        // thumb, because what it turns into is the very drag the next line
        // drives: the promotion and the first step of the carry land on one
        // pointer event, which is what "拖动跟手" means when it is written down.
        if self.promote_file_peek_press(position)? {
            return Ok(());
        }
        // A float being moved or resized owns the pointer outright, above the
        // divider for the reason it is a separate state at all: it is a window
        // over the layout, so while your hand is on it the layout underneath is
        // not being aimed at.
        if self.drive_float_drag(position)? {
            return Ok(());
        }
        // A divider drag owns the pointer outright: while one is in flight the
        // terminal hears nothing, which is the same rule an in-progress
        // selection drag already lives by.
        if self.drive_divider_drag(position)? {
            return Ok(());
        }
        // A press that has travelled past the drag threshold becomes a drag
        // (J112/J113), and a tab press on its way withdraws any activation it was
        // still holding back (J105). Both sources cross the same six pixels
        // through the same [`DragLatch`]; what differs is only what each press
        // was holding on to.
        //
        // J122 is upheld by position rather than by a flag: `drive_divider_drag`
        // has already returned above if a resize is in flight, so neither branch
        // below can be reached while one is — "one gesture owns the pointer at a
        // time", and the ordering is what says so.
        let scale = self.window.renderer.scale_factor();
        if self
            .held_tab_press_mut()
            .is_some_and(|press| press.travelled(position, scale))
        {
            let press = self
                .held_tab_press()
                .copied()
                .expect("a press that travelled is a press");
            self.begin_tab_drag(press, position)?;
        } else if self
            .held_pane_press_mut()
            .is_some_and(|press| press.latch.travelled(position, scale))
        {
            let seat = self
                .held_pane_press()
                .copied()
                .expect("a press that travelled is a press")
                .seat;
            self.begin_pane_drag(seat, position)?;
        } else if self
            .held_row_press_mut()
            .is_some_and(|press| press.latch.travelled(position, scale))
        {
            // P81/J113 — the third source crosses the same six pixels, through
            // the same latch, in the same `else if` chain: one press is in the
            // hand at a time, and which one it is was decided at the press.
            let press = self
                .held_row_press()
                .cloned()
                .expect("a press that travelled is a press");
            self.begin_row_drag(press, position)?;
        }
        // A drag owns the pointer outright, exactly as a divider drag does:
        // hover, the peek flyout, the hyperlink underline and the terminal's own
        // selection all go quiet for the length of the gesture.
        if self.drive_drag(position)? {
            return Ok(());
        }
        self.update_chrome_hover(position)?;
        // H112: the intent is armed by hovering a trigger and disarmed by leaving
        // the region. Asked after the chrome hover has been updated, because it
        // is the chrome hit test that says which trigger — if any — is under the
        // pointer, and the answer has to be this frame's.
        //
        // A drag in flight arms nothing (`armFlyOpen`'s first line, mock-up
        // 3926): every path that owns the pointer has returned above, so the only
        // way to reach here is with a free hand.
        //
        // **And not while another hover panel is on the glass** — one at a time
        // (user report, 2026-08-19), see [`HoverFloat`]. Filtering the *subject*
        // rather than skipping the call is deliberate: `observe(None)` is how
        // this host is told the pointer has left a trigger, and a call skipped
        // instead would leave an intent armed at whatever the hand was over
        // before the menu came up.
        //
        // **And not under a held gesture** (T-POINTER-CAPTURE R-7, cut 6): a press
        // that has not yet travelled — on a tab, a pane head, a row — and a
        // selection reach this line, and a flyout that opened under one would be a
        // panel nobody asked for, standing over the place the gesture is aimed at.
        let trigger = (self.hover_float_free(HoverFloat::Flyout)
            && !self.a_gesture_holds_the_pointer())
        .then(|| self.float_trigger_at(position))
        .flatten();
        self.window.float.observe(trigger, Instant::now());
        self.drive_float_hover(position)?;
        // P146/P150 — the glance's intent, armed by the row under the pointer
        // on **either** host, and disarmed by everything else. Asked here for
        // the flyout intent's own reason one line up: it is the hit tests that
        // say which row — if any — is under the pointer, and the answer has to
        // be this frame's. Every path that owns the pointer has returned above,
        // so a drag, a divider and a float carry cannot arm one.
        //
        // **And the exclusion is asked of the row** (user ruling 2026-09-07),
        // which is the one difference from the flyout's line above: a row of the
        // folder card may raise a glance while that card is on the glass, because
        // the two are one region rather than two panels — see [`glance_may_arm`].
        //
        // **Frozen under a held gesture** (T-POINTER-CAPTURE R-7, cut 6): neither
        // armed nor lit nor taken down — the card the press began on, its head
        // held, stays the card it is until the button comes up.
        if !self.a_gesture_holds_the_pointer() {
            let row = self.glancing_row_at(position);
            // The card is taken down **here**, on the move that left the row, and the
            // frame it owes is paid here too: the chrome hover above has already
            // presented by the time this runs, so a card retired without its own
            // repaint would stay on the glass until some unrelated event redrew it —
            // which under a hand that has come to rest is never (real-machine
            // capture, 2026-08-13: the glance survived the move onto a folder row).
            // And the foot's hover on whatever card is left, on the same frame
            // (0.4.4 ticket 41): the address lights or goes dark as the hand
            // crosses its edge.
            let owed = self.observe_file_peek(row, Instant::now()) | self.relight_file_peek_foot();
            if owed && self.refresh_overlay() {
                self.present_chrome_change()?;
            }
        }
        // Below every gesture that owns the pointer and beside the hover it
        // follows: the anchors under a drag or a divider were never reached, and
        // each of those paths returned above having said so. An open picker also
        // returns above, but it answers the tip on its way out — its rows are
        // anchors of their own now.
        // The peek first, and the tip only where the peek is not already
        // answering (§6). A tab that qualifies for neither is untouched by both.
        let peeked = self
            .hover_float_free(HoverFloat::LayoutPeek)
            .then(|| self.layout_peek_target_at(position))
            .flatten();
        self.note_layout_peek(peeked)?;
        // **The rail is a surface standing on the pane's own right edge**, so it
        // takes the pointer before anything the pane itself would answer with: a
        // hyperlink underlined beneath a tick is a link the tick is standing on,
        // and a mouse report sent from under one is a report about a cell nobody
        // pointed at. Every gesture that owns the pointer has already returned
        // above, so this only ever sees a free hand.
        //
        // A selection drag is the one live gesture that reaches this line — it is
        // answered further down, so that a drag pulled across the rail keeps
        // following the hand — and a rail must not light under it.
        //
        // **Above the tip**, which it was not until the glance card arrived: the
        // card is a tip whose anchor is the crest, and the crest is what this line
        // settles. Asking the anchor list first would offer the pointer whatever
        // the *previous* frame's crest was, so a hand walking down a rail would
        // see a card one tick behind it.
        // **The capsule takes the pointer above the rail** — the order the two
        // are drawn in, and the order R5 in the search-block inventory says they
        // have to be answered in: they share the pane's top-right corner, and on
        // a short pane the rail's own block reaches up under the capsule. A hand
        // on a toggle must not also be lighting a tick behind it.
        //
        // **And the capsule above the strip** (owner's ruling 2026-10-04): the
        // strip is a surface inside the pane too and a hand on one of its words
        // must not light a tick behind it, but where the two meet the capsule
        // the reader summoned is drawn on top and takes the press. Both hovers
        // read the router's answer (`pointer_target_at`, in the order of
        // `IN_PANE_SURFACES_TOP_FIRST`), so this order only says which is asked
        // first; the router already says which one owns the point.
        let on_search =
            self.drive_search_hover(self.held_mouse_route().is_none().then_some(position))?;
        let on_notice = self.drive_notice_hover(
            (self.held_mouse_route().is_none() && !on_search).then_some(position),
        )?;
        let on_command_rail = self.drive_command_rail_hover(
            (self.held_mouse_route().is_none() && !on_search && !on_notice).then_some(position),
        )?;
        // The glance card wins over anything the pane underneath it would say,
        // for the reason the rail takes the pointer at all: it is the surface on
        // top. `command_tick_anchor` answers only while a rail is hot, so
        // everywhere else this is the tip list exactly as it was.
        //
        // **And no tip under a held gesture** (T-POINTER-CAPTURE R-7, cut 6): a
        // press that has not travelled yet and a selection being drawn reach this
        // line, and a tip that settled under either would be a sentence about a
        // control the hand is not reaching for. The intent is disarmed, not left
        // standing to mature the moment the button comes up.
        let anchor = if self.a_gesture_holds_the_pointer() {
            None
        } else {
            self.command_tick_anchor()
                // The colour card, on the glance card's own terms and for its own
                // reason: its anchor is a token that `note_preview_hex_hover` settled
                // a few lines ago, and the list below still holds the *previous*
                // frame's. Asking the list first would mean a card that never
                // arrives while the hand is still, because a hand that has stopped
                // moving produces no second pointer event to find it with.
                .or_else(|| self.preview_hex_anchor())
                .or_else(|| {
                    self.owned_tooltip_anchor_at(position)
                        .filter(|(anchor, _)| !self.layout_peek_suppresses(*anchor))
                })
        };
        self.note_tooltip(anchor)?;
        // Which pane the pointer is in, settled before anything asks a question of it. Everything
        // below — the formula hover, the link's underline, the reference's underline, the flyout —
        // is answered by that pane, with no focus prerequisite and no focus side effect: the
        // window says what it is being pointed at (user ruling 2026-08-10).
        self.observe_hovered_pane()?;
        // `position` stays the window's own coordinates from here down. The flyout is a floating
        // window laid over the surface rather than a tenant of one pane, so its anchor is a point
        // on the window; translating it into some seat's corner is what used to make a peek raised
        // in one pane appear beside another.
        let now = Instant::now();
        let math_hit = self.update_math_hover(now)?;
        let hit = self.frame_hit().filter(|_| !on_command_rail && !on_search);
        let hyperlink = hit
            .filter(|_| {
                math_hit.is_none() && !matches!(self.held_mouse_route(), Some(MouseRoute::Local(_)))
            })
            .and_then(|hit| self.hyperlink_hit(hit));
        // **And the pane is asked what the disk says about it** (audit 3 C-2). An `OSC 8` target
        // is the one shape of reference that never went through the printed-path scan — the
        // program declared it and the cell carries it verbatim — so until this line existed
        // nobody had put a question about it anywhere, and the window thread asked on its own
        // behalf, on this very event. It is idempotent: an answered name, a queued one and one a
        // worker is holding all cost a map lookup, which is what makes it safe per motion event.
        if let Some((seat, hit)) = self.window.hover_pane.zip(hyperlink.as_ref()) {
            self.ask_the_worker_about_a_link_target(seat, &hit.uri);
        }
        if self.window.hyperlink_hover.observe(hyperlink, now) {
            // **The hand moved with the modifier; now it moves with the cell**
            // (§7.1.5g, user ruling 2026-08-20). While the finger meant only
            // "`Ctrl` is down over a link", `ModifiersChanged` was the whole of
            // when it could change and applying the shape there was enough. It
            // now means "a press here would answer", which is a fact about *this
            // link* — a plain hover over a readable file wears it and a plain
            // hover over a page does not — so the shape has to be recomputed
            // whenever the link under the pointer changes. Inside `observe`'s own
            // answer because that is exactly when it did: a move within one run,
            // or across the body between two of them, changes nothing to apply.
            self.apply_pointer_cursor();
            self.repaint_hovered_pane()?;
        }
        self.refresh_image_reference_underline()?;
        let peek_path = hit
            .filter(|_| {
                math_hit.is_none() && !matches!(self.held_mouse_route(), Some(MouseRoute::Local(_)))
            })
            .and_then(|hit| self.peek_target(hit));
        if self.window.peek_hover.observe(peek_path, position, now) {
            self.present_peek_overlay(None)?;
        }
        if math_hit.is_some() || matches!(self.held_mouse_route(), Some(MouseRoute::MathBlock)) {
            return Ok(());
        }
        // Above the "is the pointer over a cell" guard, deliberately: a selection
        // drag is answered in its *origin* pane's cells, which it has whether or
        // not the pointer is over a cell of the pane it is currently crossing.
        // Under the old guard a drag that left its pane simply stopped following
        // the hand until it came back.
        if matches!(self.held_mouse_route(), Some(MouseRoute::Local(_))) {
            return self.extend_local_selection();
        }
        // **And a drag already handed to a program goes on being that
        // program's** (T-STRIP-HOVER-THROUGH, confirmation review 2026-10-04),
        // on the selection's terms one line up: its moves are reported in the
        // pane the press went to, clamped into that pane's body, wherever the
        // hand is — over the capsule, the strip, a pane head or the pane next
        // door. What the pointer is over decides where a gesture *starts*; it
        // does not take one away from its owner halfway.
        if matches!(self.held_mouse_route(), Some(MouseRoute::Forward { .. })) {
            return self.forward_owned_drag_motion();
        }
        if hit.is_none() {
            return Ok(());
        }
        // **The pane under the pointer, its modes and its child** (user report,
        // 2026-08-17). A motion report is a sentence about where the hand is,
        // and it can only be true of the pane the hand is over. This used to
        // measure the cell in the pointer's pane and then read the *focused*
        // pane's modes and write into the *focused* pane's PTY — so with a
        // program tracking the mouse on the right and the pointer over the
        // left, the right-hand program was told about coordinates from a grid
        // it does not have, and lit a row nobody was pointing at. A drag that
        // began as a forwarded press keeps its origin pane through
        // `mouse_route`, which is why the button case still asks the route.
        let Some((seat, _, _)) = self.pane_hit_context() else {
            return Ok(());
        };
        let Some(hit) = self.forwarded_mouse_hit_in(seat) else {
            return Ok(());
        };
        let modes = self.leaf_terminal_modes(seat);
        let Some((sgr, button)) =
            route_forwarded_mouse_motion(self.held_mouse_route(), modes, self.window.modifiers)
        else {
            return Ok(());
        };
        let bytes = input::mouse_bytes(
            sgr,
            button,
            input::MouseProtocolEvent::Motion,
            hit.row,
            hit.column,
            self.window.modifiers,
        );
        // The third mouse door classifies itself like the other two: the enum is where "a
        // pointer sweep answers nothing" is decided (`UserInputKind::answer_kind`), not the
        // absence of a call here (`attention` plan §11.3).
        self.answer_attention(seat, UserInputKind::MouseMotion);
        self.send_mouse_input_to(seat, &bytes, "forward SGR mouse motion to PTY")
    }

    /// **Where the pointer is: the floating windows first, then the chrome
    /// behind them** (user report 2026-09-12, `docs/DESIGN.md` §7.15 ⑩).
    ///
    /// The one door every pointer question in this window goes through, hover
    /// and press alike. `b1cf054` made a float's claim terminal for the press by
    /// writing the rule into [`Self::file_row_under`] — one caller — and the
    /// hover, which does not go through that caller, went on reading the docked
    /// ladder as though the window in front of it were glass: the row hidden
    /// under a preview float lit up, and after the peek delay raised its glance
    /// card on top of the window that was covering it. The rule belongs here,
    /// where both gestures pass.
    ///
    /// **A window's claim is terminal.** [`Self::float_hit_at`] is total inside
    /// a frame — a body its tenant declines comes back
    /// [`float::FloatPart::Body`], anything the named rectangles miss comes back
    /// [`float::FloatPart::Head`] — so there is no answer of "the pointer went
    /// through". Whatever the topmost window says is the whole answer, and the
    /// panes behind it are not asked.
    ///
    /// The sweep is entered only when there is a window to sweep, on
    /// [`Self::popover_trigger_at`]'s note: `float_hit_at` measures two
    /// captions before it looks at anything, and a window with nothing floating
    /// should pay none of it.
    ///
    /// **Then the surfaces inside a pane — the search capsule, then a notice
    /// strip — and only then the docked chrome** (T-STRIP-HOVER-THROUGH,
    /// 2026-10-04; the capsule above the strip by the owner's ruling of the same
    /// day). The rule is the one above, one layer down: the pointer is asked in
    /// the order the glass is painted, and both are painted over every pane's
    /// own chrome, in the order [`crate::IN_PANE_SURFACES_TOP_FIRST`] states for
    /// the paint and for this router at once. The ladder in
    /// [`Self::docked_chrome_target_at`] knows nothing about strips, so asked
    /// first it answered for whatever the band was covering — and the hover, the
    /// files flyout's trigger, the `⌄`'s rest clock and the press router all read
    /// that answer, while the strip's own hover and press asked a second list
    /// beside it. A strip with nothing to press claims nothing
    /// ([`Self::docked_notice_at`]), so a confirmation pill leaves the document
    /// under it answering as before.
    pub(crate) fn pointer_target_at(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Option<PointerTarget> {
        if self.window.float.hit_order().next().is_some()
            && let Some((id, part)) = self.float_hit_at(position)
        {
            return Some(PointerTarget::Float(id, part));
        }
        // The surfaces that stand inside a pane, top first — the one list the
        // overlay's paint order is also read from (`OverlayStack::flattened`),
        // so the surface the glass shows on top is the surface that answers.
        for surface in IN_PANE_SURFACES_TOP_FIRST {
            let claim = match surface {
                InPaneSurface::SearchCapsule => {
                    self.search_part_at(position).map(PointerTarget::Search)
                }
                InPaneSurface::NoticeStrip => self
                    .docked_notice_at(position)
                    .map(|(seat, element)| PointerTarget::Notice(seat, element)),
            };
            if claim.is_some() {
                // **Unless a band painted above the in-pane surfaces covers
                // the point** (confirmation review, 2026-10-04): a palette list
                // or a menu row standing over the strip is the palette's or the
                // menu's, and it answers through its own door. The point then
                // reads as what the docked ladder says, exactly as it did
                // before there were in-pane surfaces in this router.
                if self.painted_over_in_pane_at(position, &OVER_IN_PANE_TOP_FIRST) {
                    break;
                }
                return claim;
            }
        }
        self.docked_chrome_target_at(position)
            .map(PointerTarget::Chrome)
    }

    /// **Which surface inside a pane owns this point, if any** — the router's
    /// answer ([`Self::pointer_target_at`]) read as a layer rather than as a
    /// part, for the readers that only need to know *whether* the point is
    /// spoken for: the press of any button, the wheel and the tip
    /// (T-STRIP-HOVER-THROUGH, owner's ruling 2026-10-04).
    ///
    /// A floating window's own pill counts too — it is a strip standing inside
    /// that window's body ([`Self::notice_at`] names it), so a notch or a right
    /// click on it is not one on the document under it.
    pub(in crate::runtime) fn in_pane_surface_at(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Option<InPaneSurface> {
        match self.pointer_target_at(position)? {
            PointerTarget::Search(_) => Some(InPaneSurface::SearchCapsule),
            PointerTarget::Notice(..) => Some(InPaneSurface::NoticeStrip),
            PointerTarget::Float(..) => {
                self.notice_at(position).map(|_| InPaneSurface::NoticeStrip)
            }
            PointerTarget::Chrome(_) => None,
        }
    }

    /// **Whether one of `families` — bands painted above the in-pane surfaces —
    /// takes the pointer at this point** (T-STRIP-HOVER-THROUGH, confirmation
    /// review 2026-10-04).
    ///
    /// `families` is [`OVER_IN_PANE_TOP_FIRST`] for a pane's own surfaces, and
    /// the part of it above [`OverInPane::Float`] for a floating window's own
    /// pill, which only what is painted over the window can cover. Each family
    /// is asked by the hit test its own door uses, so "covered" here is exactly
    /// "that door would have taken the gesture".
    pub(in crate::runtime) fn painted_over_in_pane_at(
        &mut self,
        position: PhysicalPosition<f64>,
        families: &[OverInPane],
    ) -> bool {
        families
            .iter()
            .any(|family| self.over_in_pane_claims(*family, position))
    }

    /// The topmost band of [`OVER_IN_PANE_TOP_FIRST`] that takes the pointer
    /// here, read in the list's own order. Floating windows are not asked
    /// again (see [`Self::over_in_pane_claims`]); they have stations of their
    /// own in every reader that asks this.
    pub(in crate::runtime) fn topmost_band_over_in_pane_at(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Option<OverInPane> {
        OVER_IN_PANE_TOP_FIRST
            .into_iter()
            .find(|family| self.over_in_pane_claims(*family, position))
    }

    fn over_in_pane_claims(&mut self, family: OverInPane, position: PhysicalPosition<f64>) -> bool {
        let (x, y) = (position.x, position.y);
        #[expect(
            clippy::cast_possible_truncation,
            reason = "a pointer position is a surface coordinate, as every hit test here reads it"
        )]
        let (fx, fy) = (x as f32, y as f32);
        match family {
            OverInPane::FilePeek => self.file_peek_holds([fx, fy]),
            OverInPane::Toast => toast::at(&self.window.toast_layouts, fx, fy).is_some(),
            OverInPane::Palette => self
                .window
                .palette_layout
                .clone()
                .is_some_and(|layout| palette::wheel_part(&layout, x, y).is_some()),
            OverInPane::TabMenu => self
                .tab_menu_layout()
                .is_some_and(|layout| profiles::tab_menu_hit(&layout, x, y).is_some()),
            OverInPane::TermMenu => self
                .term_menu_layout()
                .is_some_and(|layout| profiles::term_menu_hit(&layout, x, y).is_some()),
            OverInPane::GitMenu => self
                .git_menu_layout()
                .is_some_and(|layout| profiles::git_menu_hit(&layout, x, y).is_some()),
            OverInPane::PaneMenu => self
                .pane_menu_layout()
                .is_some_and(|layout| profiles::pane_menu_hit(&layout, x, y).is_some()),
            OverInPane::FileMenu => self
                .file_menu_layout()
                .is_some_and(|layout| profiles::file_menu_hit(&layout, x, y).is_some()),
            // The modal band: the full-window cards and the settings sheet,
            // which cover everything, and the four menus staged in the same
            // band, which cover their own frames.
            OverInPane::Modal => {
                if self.a_modal_covers_the_window()
                    || self
                        .profile_menu_layout()
                        .is_some_and(|layout| layout.contains(fx, fy))
                    || self
                        .root_menu_layout()
                        .is_some_and(|layout| profiles::root_menu_hit(&layout, x, y).is_some())
                {
                    return true;
                }
                if self.window.graph_filter_menu.is_some()
                    && self.graph_filter_menu_layout().is_some_and(|layout| {
                        profiles::git_filter_menu_hit(&layout, x, y).is_some()
                    })
                {
                    return true;
                }
                if self
                    .video_rate_menu_layout()
                    .is_some_and(|layout| profiles::rate_list_hit(&layout, x, y).is_some())
                {
                    return true;
                }
                let Some(seat) = self.preview_menu_seat() else {
                    return false;
                };
                let items = self.preview_menu_items(seat);
                self.preview_menu_layout().is_some_and(|layout| {
                    profiles::preview_menu_hit(&layout, &items, x, y).is_some()
                })
            }
            // **Answered before this list is ever read**: a window's claim is
            // the router's first step and is terminal there, so a point that
            // reaches an in-pane claim is one no window stands over — and a
            // window's own pill is asked only about the part of the list above
            // this family. Asking the windows here again would be a second
            // reader of the float question (`the_press_and_the_hover_ask_one_router`).
            OverInPane::Float => false,
            OverInPane::WebSheet => self
                .window
                .web_sheet_layouts
                .iter()
                .any(|(seat, layout)| websheet::hit(layout, *seat, fx, fy).is_some()),
        }
    }

    /// A press of any button on a surface inside a pane: the left button is the
    /// surface's own verb, every other button is swallowed. Returns whether the
    /// point was one of theirs at all.
    pub(in crate::runtime) fn press_in_pane_surface(
        &mut self,
        button: MouseButton,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        let Some(surface) = self.in_pane_surface_at(position) else {
            return Ok(false);
        };
        if button == MouseButton::Left {
            match surface {
                InPaneSurface::SearchCapsule => self.press_search(position)?,
                InPaneSurface::NoticeStrip => self.press_notice(position)?,
            };
        }
        Ok(true)
    }

    /// **The tip under the pointer, from the layer that owns the point**
    /// (T-STRIP-HOVER-THROUGH, owner's ruling 2026-10-04).
    ///
    /// The anchor list is one flat list of every tippable box, so a control
    /// hidden under a surface inside a pane is still in it. The router says
    /// which layer the hand is on: on the capsule only the capsule's own
    /// controls speak, on a strip nothing does (it has no tips, and what it
    /// covers is covered), and anywhere else a capsule control cannot be the
    /// one under the hand.
    pub(in crate::runtime) fn owned_tooltip_anchor_at(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Option<(tooltip::TooltipAnchorId, tooltip::TipFace)> {
        let owner = self.in_pane_surface_at(position);
        self.tooltip_anchor_at(position).filter(|(id, _)| {
            let capsule_control = matches!(id, tooltip::TooltipAnchorId::SearchControl(_));
            match owner {
                Some(InPaneSurface::SearchCapsule) => capsule_control,
                Some(InPaneSurface::NoticeStrip) => false,
                None => !capsule_control,
            }
        })
    }

    pub(crate) fn update_chrome_hover(&mut self, position: PhysicalPosition<f64>) -> Result<()> {
        // R2's open trigger, asked before the hover is read: opening the rail
        // changes what the pointer is over, and asking in the other order would
        // light up a row one frame after the panel that holds it.
        self.drive_rail_zone(Some(position));
        // **The download sheet answers the hover before the window does**, in
        // the order it is drawn and for the reason its press is claimed above
        // the whole chrome router: it is an overlay standing on one seat's
        // body, so nothing the router can name is in front of it there.
        //
        // Asked here and not inside [`Self::chrome_target_at`] because only the
        // hover is the sheet's to answer this way — the press is
        // [`Self::press_web_sheet`]'s, which swallows the card and the scrim
        // whole, and a router that also returned the sheet's controls would be
        // two doors onto one press.
        let sheet = self
            .window
            .web_sheet_layouts
            .iter()
            .find_map(|(seat, layout)| {
                websheet::hit(layout, *seat, position.x as f32, position.y as f32)
            });
        // One question, asked once, for both halves below.
        let target = self.pointer_target_at(position);
        let hover = sheet.or(match target {
            Some(PointerTarget::Chrome(target)) => Some(target),
            // **A window is opaque to the hover** (user report 2026-09-12): a
            // point inside a float is the float's, so there is no docked chrome
            // under this pointer to light.
            Some(PointerTarget::Float(..)) | None => None,
            // **And a strip is opaque to it the same way**
            // (T-STRIP-HOVER-THROUGH): the strip lights its own words through
            // `drive_notice_hover`, and the chrome it covers lights nothing.
            Some(PointerTarget::Notice(..) | PointerTarget::Search(_)) => None,
        });
        // `.pane:hover` is a second question about the same pointer, and it has
        // to be asked here rather than derived from `hover`: over a terminal's
        // body `hover` is `None`, because a terminal is not chrome, and that is
        // most of the pane.
        //
        // **And therefore it needs the rail's sovereignty stated separately.**
        // `hover` gets it from [`seats::ChromeTarget::RailBody`]; this question
        // reads the seat layout, and the seat layout keeps only the *parked*
        // width clear of an icon rail — so under an open one it would go on
        // naming the pane the rail is standing over.
        //
        // **And a float's the same way, and for the same reason the router
        // states once** (2026-09-12): the seat layout is the docked geometry and
        // knows nothing about the windows drawn over it, so a pane a float is
        // covering would go on wearing `.pane:hover` — and on showing the four
        // head controls that come with it — under a hand that is on the window.
        let pane = (!matches!(target, Some(PointerTarget::Float(..)))
            && !self.panel_covers(position))
        .then(|| seats::pane_at(&self.seat_layout, position.x, position.y))
        .flatten();
        self.update_chrome_hover_target_in_pane(hover, pane)
    }

    fn update_chrome_hover_target(&mut self, hover: Option<seats::ChromeTarget>) -> Result<()> {
        // A caller that has decided the pointer belongs to something floating
        // over the panes — an open picker, the restore prompt — is saying the
        // pointer is not in a pane either.
        self.update_chrome_hover_target_in_pane(hover, None)
    }

    /// The pointer wears the shape of what it is over: a diagonal arrow on a
    /// pinned float's grip and an open hand on its header, a resize arrow along
    /// a divider's axis, the ordinary arrow everywhere else. Each is kept for
    /// the whole drag it starts, even when the pointer slips off the band or the
    /// grip it began on.
    pub(crate) fn apply_pointer_cursor(&mut self) {
        let grasp = float_grasp(
            self.held_float_drag().copied().map(|drag| drag.kind),
            self.window.float_hover.map(|(_, part)| part),
            // The window **under the pointer**, not "is any window pinned": a
            // peek standing over a pinned one would otherwise borrow its grab
            // hand, and a header that is not a handle would advertise itself as
            // one (2026-08-12).
            self.window
                .float_hover
                .is_some_and(|(id, _)| self.window.float.is_pinned(id)),
        )
        // **And the glance card's head, which is a header this window draws
        // without a float behind it** (user ruling 2026-08-27, §7.29).
        //
        // Second rather than first, and `or_else` rather than a fourth argument,
        // because the card is *above* every float on the glass: when it is up
        // and the pointer is on it, no float is under the pointer at all, so the
        // two can never both answer. Where they could — a carry already in
        // flight — the float's answer is the one that must win, and asking it
        // first is what makes that true by construction.
        .or_else(|| self.file_peek_head_grasp());
        let divider_axis = self.held_divider_drag().map(|drag| drag.dir).or_else(|| {
            match self.window.seat_pointer.hover {
                Some(seats::ChromeTarget::Divider(split)) => self
                    .seats
                    .split_slots(&self.seat_layout)
                    .into_iter()
                    .find(|slot| slot.id == split)
                    .map(|slot| slot.dir),
                _ => None,
            }
        });
        // **Inside the page, the page decides.** A hosted document says what
        // its own rectangle means — a link, a text field, a resize grip — and
        // this window has no way to know any of it. Outside that rectangle the
        // answer is this window's, exactly as it always was, which is why the
        // page's answer is asked for first and only here.
        if let Some(cursor) = self
            .window
            .pointer_position
            .filter(|position| self.point_is_on_the_web_page(*position))
            .and(self.window.web_cursor)
            .and_then(web_page_cursor)
        {
            // An owner-thread door (`doors::SetCursor`, whose station the meter enters). A
            // refusal leaves the cursor its shape until the next pointer event.
            let _ = bt_platform::admission::admitted::<bt_platform::admission::doors::SetCursor, _>(
                |token| crate::owner_door::set_cursor(token, &self.window.window, cursor.into()),
            );
            return;
        }
        let cursor = pointer_cursor(
            self.held_drag().is_some(),
            grasp,
            divider_axis,
            // The glance card's folder address is a link too (user ruling
            // 2026-09-20): pressing it goes somewhere.
            self.preview_link_grasp()
                || self.terminal_link_grasp()
                || self.file_peek_foot_grasp()
                || self.preview_neighbour_hover.is_some(),
            self.window.command_rail_hover.is_some(),
            // **A side button outranks the open hand of the picture it stands
            // on** (T-PREVIEW-NEIGHBOUR-BUTTON-HOVER): a press there steps the
            // folder rather than taking hold of the picture — `press_video_at`
            // asks the button first — so the finger says what the press will
            // do. A pan already held keeps its closed hand.
            self.image_grasp().filter(|grasp| {
                matches!(grasp, ImageGrasp::Closed) || self.preview_neighbour_hover.is_none()
            }),
        );
        // The same door, the other branch.
        let _ = bt_platform::admission::admitted::<bt_platform::admission::doors::SetCursor, _>(
            |token| crate::owner_door::set_cursor(token, &self.window.window, cursor.into()),
        );
    }

    /// **What the auto-scroll is looking at this instant** — the run under the
    /// hand, where its list currently stands, and where the hand is (缺陷 #188).
    ///
    /// Its own function because both the tick and the deadline ask exactly this,
    /// and a clock whose "is anything owed" and "do it" read the geometry two
    /// different ways is a clock that wakes up to be told there was nothing to
    /// do.
    ///
    /// **A file row is offered the band like everything else, since 2026-08-30.**
    /// This used to turn one away, and it said so as §7.1.6b′ ③'s refusal rather
    /// than a second one — *"没有任何 tab 面会接一个文件行,所以也没有任何 tab 面
    /// 有理由为它挪动自己"*. The premise is what changed: every tab surface takes
    /// a row now ([`super::tabs::row_strip_landing`]), so a hand carrying one to the foot of a
    /// long card column has exactly the reason ③ said it did not have. The gate
    /// is gone rather than inverted — this function asks nothing about what is in
    /// the hand any more, which is the shape it had before ③ needed saying.
    fn drag_autoscroll_aim(
        &self,
        now: Instant,
    ) -> Option<(seats::TabRun, f32, PhysicalPosition<f64>)> {
        let drag = self.held_drag()?;
        let run = self.tab_run(now)?;
        Some((run, self.tab_run_scroll(), drag.pointer))
    }

    /// Everything a drag does on the way in, whatever it is carrying (J112).
    ///
    /// The three things here are the three the mock-up's `startDrag` does for
    /// every source alike: put away what was explaining the thing you just picked
    /// up, take the pointer, and record the gesture. Anything that varies by
    /// source has already happened in the caller.
    pub(in crate::runtime) fn begin_drag(
        &mut self,
        source: DragSource,
        carry: DragCarry,
        position: PhysicalPosition<f64>,
        home: Option<[f32; 4]>,
    ) -> Result<()> {
        // **A zoomed tab lets the zoom go the moment anything is picked up**
        // (§7.1.6l), before the first landing is offered.
        //
        // The rule zoom lives under is that any verb which changes the tree lets
        // it go, and a drag is the gesture that *aims* at the tree before it
        // changes it: every landing this window offers — an edge of a pane, a
        // rim, a centre to swap with, a preview to open a file into — is a place
        // on a picture a zoomed stage is not showing. Beginning a drag over one
        // pane would ask the hand to aim at panes it cannot see, and the drop
        // preview is computed by the very `solve` the frame ran (M155/D4), so it
        // would be drawn from a tiling nobody is looking at.
        //
        // Here rather than in `begin_pane_drag`, because it is true of every
        // source alike — a tab, a files row and a pane all land in this tree —
        // and this is the one function all of them pass through. A drag that
        // arrives from *another* window needs no counterpart: §7.1.6k lands a
        // foreign pane on this window's tab strip, not in this tab's tree, so
        // there is nothing to aim at here for it to be unable to see.
        if let Some(stage) = self.seats.zoom() {
            self.toggle_pane_zoom(stage)?;
        }
        // `hidePeek()` is the first line of `startDrag` (6482), and L135 is why:
        // a schematic left hanging under a thing that is now moving would be
        // describing where that thing used to be.
        self.hide_layout_peek()?;
        // And the glance card, for the same sentence one surface further in: a
        // row that is now travelling is not a row the pointer is resting on
        // (P145 — "gone on leave/press/scroll/**drag**").
        self.hide_file_peek();
        // **F2 — the application takes the pointer too.** Opened here rather than
        // on the first move that crosses a boundary, because the two numbers F5
        // needs are facts about the *press* and there is no second chance to read
        // them.
        self.open_broker(&source, position);
        self.latch_drag(Drag {
            source,
            carry,
            pointer: position,
            landing: None,
            paste_offer: None,
            home,
            spring: SpringGate::default(),
            autoscroll_ticked_at: None,
            seam: None,
        });
        // Hover goes quiet for the whole gesture: while something is in your hand
        // the chrome has nothing to offer the pointer, and a `×` lighting up
        // under a tab that is sliding past is an affordance that cannot be taken.
        //
        // This is also where J117's pinning lands, and deliberately not in a
        // second call of its own: clearing the hover target re-applies the
        // pointer's shape, and the shape is a function of `self.drag` — which was
        // set one line ago. One expression decides it, in one place, for both the
        // taking and the letting go.
        self.update_chrome_hover_target(None)
    }

    /// Where this drag would land if the hand opened now — **the seam U5 plugged
    /// into** (K123-K135).
    ///
    /// Pure: it reads the window and answers a [`DropLanding`], and the live half
    /// of whatever it answers is applied by [`Runtime::drive_drag`] afterwards.
    /// Keeping the survey and the commitment apart is what lets the geometry grow
    /// without the state machine growing with it, and it is why this takes a
    /// source and a position rather than `&self.drag`: the question "what is
    /// under the pointer" has nothing to do with how far a tab has slid.
    ///
    /// **The priority chain, and why it is in this order.**
    ///
    /// 1. **The strip, whatever is in the hand** (K123, 6786-6787). It is asked
    ///    first because the strip is a surface in its own right and sits above
    ///    the layout, not because a tab belongs to it — a *pane* over the strip
    ///    is K124's tearing, and a tab over the layout is N159's merge. Neither
    ///    source is confined to one surface, and reading the source before the
    ///    rectangle is what used to make it look like they were.
    /// 2. **A tab over its own layout is nothing** (K129, 6934). This test only
    ///    ever passes because of the flip in [`Runtime::leave_strip`]: while the
    ///    dragged tab is the one on screen there is no other layout for it to
    ///    join, and the merge would be a tab merging into itself.
    /// 3. **The layout's rim, then a pane's zones** — [`seats::aim_at_layout`],
    ///    which carries K127, K128 and K130-K134 and states the rim-before-pane
    ///    ruling at length.
    /// 4. **Never onto yourself** (K135, 7101): a pane held over its own
    ///    rectangle has no landing at all, in any zone. Applied to the aim rather
    ///    than inside it, because "which pane is this" is a fact about the
    ///    pointer and "is that pane the one in my hand" is a fact about the hand.
    ///
    /// It re-reads the strip's geometry rather than being handed it, and that is
    /// a deliberate cost: a surveyor that depends on what its caller happened to
    /// measure is a surveyor that cannot grow a branch without threading a second
    /// argument through every existing one. The price is one strip solve per
    /// pointer move, on a strip of at most a few dozen tabs.
    pub(in crate::runtime) fn survey_drop(
        &self,
        source: &DragSource,
        home: Option<[f32; 4]>,
        position: PhysicalPosition<f64>,
        seam: &mut Option<usize>,
    ) -> Option<DropLanding> {
        let scale = self.window.renderer.scale_factor() as f32;
        // **The seam latch is cleared here and set in exactly one place below**
        // (user ruling 2026-09-06). A hand that has left the tab list altogether
        // — for the layout, for another window's glass, for its own home ground
        // — is not standing in any seam, and a latch that survived the departure
        // would give the widened reach of [`seats::TAB_SEAM_RELEASE_LOGICAL_PX`]
        // to a re-entry that has not earned it.
        *seam = None;
        // **P86 — home ground, asked before anything else.** A payload let go
        // over the very rectangle it was picked up from has landed nowhere, in
        // any zone and on any surface. It is K135's sentence for a source that
        // is not a pane, and it is asked first for K135's reason: "is this where
        // I picked it up" is a fact about the hand, and no amount of geometry
        // underneath can make a retraction mean something else.
        if over_home_ground(home, position) {
            return None;
        }
        if let Some(run) = self.tab_run(Instant::now())
            && run.contains(position.x, position.y)
        {
            return self.survey_strip(source, &run, position, seam);
        }
        let showing = self.window.tabs[self.window.active_tab].id;
        // K129 — dragging the active tab onto its own layout is meaningless.
        if *source == DragSource::Tab(showing) {
            return None;
        }
        // **§7.1.6k′ (user ruling 2026-08-23) — the policy record that stood
        // here has been cashed in, so there is nothing left to refuse.**
        //
        // What used to be here was a `return None` for a pane whose tab is not
        // the one on screen, with §7.1.6k's own words beside it: *"离家的 pane
        // 在这张舞台上没有落点,这是政策位不是墙(§7.0 法则③)… 要把那扇门开出来是
        // 它自己的一片(从一棵树里摘下、落进另一棵),现在是未做而不是做不了"*. The
        // user met that state on the machine — spring across to the target tab,
        // aim at the stage to choose a side, and the stage answered nothing at
        // all — and ruled the door open. So a pane the spring left behind in
        // another tab is offered **exactly** the zones a pane of this tab is,
        // and the box is drawn the same way.
        //
        // The type's objection was real and it is answered rather than ignored:
        // `DropCargo::Pane` names a seat **of the tree being planned**, so a
        // foreign pane is not a cargo it can carry. It arrives as
        // `DropCargo::Layout` instead — a one-leaf subtree, renumbered on the
        // way in like any arriving tab's, which is the very route the rim
        // append has taken since §7.1.6k. [`Runtime::plan_inputs_for`] chooses
        // between the two shapes in one place, so "what may a foreign pane land
        // on" has exactly one author and is not re-decided here.
        let aim = seats::aim_at_layout(
            &self.seat_layout,
            self.layout_host_rect(),
            self.seats.pane_count(),
            scale,
            position.x,
            position.y,
        )?;
        landing_for_aim(source, showing, aim)
    }

    /// **Whether the glass under this pointer is this window's own**
    /// (multiwindow slice F2).
    ///
    /// Asked of the window manager and not of a rectangle, and the difference is
    /// the whole of F2's correctness. Two Folio windows overlap all the time: a
    /// pointer resting on B's tab list is *inside A's client rectangle* whenever
    /// B is on top of A, so a source that surveyed its own geometry would light a
    /// slot in A and hand the payload to A when the hand opened, while the reader
    /// watched B. Z-order, minimisation and everybody else's windows decide this,
    /// and none of them is visible from here.
    ///
    /// A window this process cannot ask about answers `true`, which is the
    /// conservative half **for a gesture that moves panes**: with no answer, the
    /// gesture is the ordinary one it always was, in the window that is holding
    /// it. It is not the conservative half for a text write, which is why the
    /// third answer is kept rather than folded away — see [`GlassHere`].
    fn pointer_is_on_our_own_glass(&self, position: PhysicalPosition<f64>) -> bool {
        glass_allows_a_drop(self.glass_here(position))
    }

    fn drive_drag(&mut self, position: PhysicalPosition<f64>) -> Result<bool> {
        let Some(mut drag) = self.held_drag().cloned() else {
            return Ok(false);
        };
        // What is in the hand can go away underneath the gesture — a background
        // shell exits and `reap_exited_tabs` closes its tab, or a seat is closed
        // by a verb this window ran for some other reason. There is then nothing
        // left to drag, and the state must not survive the thing it points at.
        if !self.drag_source_lives(&drag.source) {
            self.drop_drag();
            // F2: and the application's pointer with it — see [`Self::finish_drag`].
            self.app.drag_broker = None;
            self.apply_pointer_cursor();
            if self.refresh_chrome() {
                self.present_chrome_change()?;
            }
            return Ok(true);
        }
        drag.pointer = position;
        self.leave_strip(&mut drag, position)?;
        // **F2 — the window that is holding the payload offers nothing while the
        // hand is over somebody else's glass.**
        //
        // Asked before the survey rather than filtered out of it, because it is
        // not a fact about geometry at all: the pointer may be squarely inside
        // this window's tab list and still be resting on the window that is
        // sitting on top of it. What the target offers is the *target's* to say,
        // and it says it through [`FolioApp::drive_drag_broker`].
        let ours = self.pointer_is_on_our_own_glass(position);
        // Borrowed out of the clone so the survey can keep `&self`: the seam
        // latch is state of *this gesture* and the runtime holds none of it.
        let mut seam = drag.seam;
        drag.landing = ours
            .then(|| self.survey_drop(&drag.source, drag.home, position, &mut seam))
            .flatten();
        // **And what that landing is promising, if it is promising a text
        // write** (review 2026-09-17 P1-a). Read here, in the same breath as the
        // landing it belongs to, because this is the moment the box on screen is
        // decided — the release then has something taken at a *different* moment
        // to compare its own reading against. See [`PasteOffer`].
        drag.paste_offer = self.paste_offer_at(drag.landing);
        // **A hand on another window's glass is in no seam of this one.** `ours`
        // is false there and the survey never runs, so the latch has to be
        // cleared by the same fact that skipped it — otherwise a hand that left
        // over a seam and came back would re-enter it with the widened reach it
        // had not earned.
        drag.seam = if ours { seam } else { None };
        self.publish_to_broker(&drag, position, ours);
        // **§7.1.6k — the spring is told what the survey answered, not where the
        // pointer is.** One reading of the geometry per move, and the dwell then
        // agrees with the drop by construction: a tab the strip would not hand
        // this pane to is a tab the hand cannot spring to either, and the card
        // column's refusal (②) reaches the spring through the same door without
        // being said twice.
        drag.spring.observe(
            match drag.landing {
                Some(DropLanding::StripAdopt { tab }) => Some(tab),
                _ => None,
            },
            Instant::now(),
        );
        if let (Some(DropLanding::StripReorder { slot }), Some(tab), Some(carry)) =
            (drag.landing, drag.tab(), drag.tab_carry())
        {
            drag.carry = DragCarry::Tab(self.settle_strip_reorder(tab, carry, slot, position));
        }
        self.latch_drag(drag);
        // The ghost lives in the overlay rather than in the chrome, and it does
        // not need its own repaint call: `refresh_chrome` rebuilds the overlay
        // from the same choke point and answers `true` if *either* changed. On a
        // pane drag the chrome is identical frame to frame and the overlay is the
        // only thing moving, which is exactly the case that choke point exists
        // for.
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// Whether the thing this drag is carrying is still in the window.
    fn drag_source_lives(&self, source: &DragSource) -> bool {
        match source {
            DragSource::Tab(tab) => self
                .window
                .tabs
                .iter()
                .any(|candidate| candidate.id == *tab),
            // Asked of the pane's **own** tab (§7.1.6k). Reading the tab on
            // screen was right while a pane drag could not outlive its tab being
            // drawn; with the spring it is the bug that ends the gesture on the
            // first pointer move after a switch, because the seat is of course
            // not in the tree that just arrived.
            DragSource::Pane(leaf) => self
                .tab_state(leaf.tab)
                .is_some_and(|tab| tab.seats.tree().contains(leaf.seat)),
            // A row's payload is a *path*, and a path does not stop existing
            // because the list it was read out of was rebuilt — which is the
            // whole reason the payload is the identity rather than an index
            // (P87). Whether the file is still on the disk is the drop's
            // question and it is asked where it can be answered: the read that
            // fills the buffer, or the walk that fills the column.
            DragSource::Row(_) => true,
        }
    }

    /// Let go (K118, K121, J120, and the mock-up's commit table at 7202-7231).
    ///
    /// One question: what did the last survey answer?
    ///
    /// * **A landing.** It decides. The only landing this slice has is the strip
    ///   reorder, and it decided already — it was applied live, slot by slot, as
    ///   the tab travelled — so there is nothing to commit and nothing to
    ///   rebuild. The tab hands its offset to the settle, the settle runs it down
    ///   to its slot, and the strip that was already on screen carries on being
    ///   the strip (K122).
    /// * **No landing — J120.** The carried thing goes back to the slot the drag
    ///   began in, sliding rather than jumping, displaced neighbours travelling
    ///   home with it.
    ///
    /// **J120 is not a cancel and not a commit, and the distinction is not
    /// pedantry.** It shares [`Runtime::settle_home`] with Esc because the
    /// *motion* is the same one — there is only one way for a thing to go back
    /// where it came from — but nothing else about the two is. A cancel is the
    /// user retracting a gesture; this is the gesture completing and finding
    /// nowhere to be. The difference shows up in what each leaves behind: both
    /// keep the press's activation (J108), and neither writes the session,
    /// because a drag that landed nowhere chose nothing to record.
    pub(in crate::runtime) fn release_drag(&mut self) -> Result<bool> {
        let Some(drag) = self.take_drag() else {
            return Ok(false);
        };
        let now = Instant::now();
        let motion = self.app.motion;
        // A gesture is not a click, and it is not half of one either.
        self.drop_tab_press();
        self.drop_pane_press();
        self.drop_row_press();
        self.window.tab_clicks.interrupt();
        // **F2 — the hand may have opened over another window, or over none.**
        //
        // Asked before the local verdict rather than folded into it, because the
        // two answer about different surfaces: `release_verdict` reads a landing
        // this window surveyed, and there is no such landing to read when the
        // pointer was never over this window's glass. What is left to this window
        // on those paths is J120's settle, which is the same thing it does for a
        // release that landed nowhere — the payload has not moved, and everything
        // that will move it happens at the loop's door.
        if self.hand_over_across_windows(&drag)? {
            return self.finish_drag();
        }
        match release_verdict(drag.landing) {
            DragRelease::Commit => {
                if let (Some(tab), Some(carry)) = (drag.tab(), drag.tab_carry())
                    && let Some(index) = self
                        .window
                        .tabs
                        .iter()
                        .position(|candidate| candidate.id == tab)
                {
                    // K121 as re-ruled: the settle and nothing else. See
                    // [`TabState::settle_into_slot`] for why the wash that used
                    // to be started here belongs to a hand-over alone.
                    self.window.tabs[index].settle_into_slot(carry.offset, now, motion);
                    // The strip's order is the file's order, and a reorder is a
                    // choice the user made rather than a state being explored
                    // (§5.1). A drag that moved nothing decided nothing, and the
                    // activation it did commit has already recorded itself.
                    if carry.moved {
                        self.mark_session_dirty(now);
                    }
                }
            }
            // A drop that was refused between the last survey and the release —
            // the pointer's answer is a function of a tree and a viewport, and
            // both can move under a still hand — has landed nowhere, which is
            // exactly what J120 is for. One outcome, reached two ways.
            DragRelease::Land if self.commit_layout_drop(&drag)? => {}
            // N157, and the same "one outcome, reached two ways" above it: a
            // tear-out the tree refuses between the survey and the release (the
            // pane's sibling closed under a still hand, so G84 now applies) has
            // landed nowhere. A pane going home is a no-op by construction — the
            // tree was never touched — which is why this can be tried and
            // abandoned safely.
            DragRelease::Extract { slot } if self.commit_strip_extract(&drag, slot)? => {}
            // §7.1.6k, and the same "one outcome, reached two ways" a third time:
            // a tab that stopped existing under a still hand, or a tree that
            // stopped fitting, has been landed on by nobody.
            DragRelease::Adopt { tab } if self.commit_strip_adopt(&drag, tab)? => {}
            DragRelease::Extract { .. }
            | DragRelease::Adopt { .. }
            | DragRelease::Land
            | DragRelease::Home => self.settle_home(&drag),
        }
        self.finish_drag()
    }

    /// J119 — "never mind".
    ///
    /// Esc, and the pointer stream ending without a button-up. Everything the
    /// gesture put on screen comes down and **no drop is committed**; the carried
    /// thing goes home by the same route J120 uses.
    ///
    /// **Deviation, recorded.** The mock-up's `cancelDrag` settles the tab into
    /// whatever slot the live reorder last put it in (7153-7165) — it undoes the
    /// *drop*, not the reordering. J120 rules that the native build reads the
    /// mock-up's own sentence literally instead: the reorder is as much a commit
    /// as the drop is, it was made by the same gesture, and a cancel that keeps
    /// half of what it cancelled leaves the user to undo the rest by hand.
    ///
    /// What Esc does *not* undo is the activation (J108): the press chose this
    /// tab, and a cancelled drag does not unchoose it. Nothing here has to say so
    /// — the promise was paid the moment the drag began.
    pub(crate) fn cancel_drag(&mut self) -> Result<bool> {
        let Some(drag) = self.take_drag() else {
            return Ok(false);
        };
        self.drop_tab_press();
        self.drop_pane_press();
        self.drop_row_press();
        self.send_the_drag_home(&drag)
    }

    /// **A drag already let go of, sent home** — the cancel's own business, for a drag that is no
    /// longer in the slot: [`Self::cancel_drag`]'s, and a capture's ending's
    /// ([`Self::end_capture`]).
    pub(crate) fn send_the_drag_home(&mut self, drag: &Drag) -> Result<bool> {
        self.window.tab_clicks.interrupt();
        self.settle_home(drag);
        self.finish_drag()
    }

    /// What both exits do once the gesture's own business is finished.
    ///
    /// One place, because these are the four things that are true of *ending* a
    /// drag rather than of any particular way of ending one — and the mock-up
    /// puts the same four in both `cancelDrag` and its `pointerup` (7166-7183
    /// against 7189-7201) for exactly that reason.
    /// Answers `true` — a drag that got this far consumed the event that ended
    /// it, which is what both callers report to their own callers.
    fn finish_drag(&mut self) -> Result<bool> {
        // **F2 — and the fifth thing, which is that the application's pointer
        // goes down with the window's.** Every exit passes through here (Esc, the
        // release, and the source's own capture loss), so the broker has one
        // grave and the highlight it was drawing in some other window is taken
        // down by that window's next turn — which is this one.
        self.app.drag_broker = None;
        // **缺陷 #189 — the room the column was holding goes back, and the list
        // comes back with it.**
        //
        // A card column reserves a slot's worth of scroll for the stand-in
        // ([`Self::strip_guests`]), so a hand that ran the list to its end while
        // a pane was in the air left `rail_scroll` one card-pitch past where a
        // column with no guest can go. Where the drop *made* that card the two
        // are already equal and this changes nothing — the list really is a card
        // longer. Where it did not — the pane went into a tab, or the gesture
        // was abandoned — the offset would outlive its reason and the column
        // would stand with a card-tall blank under its last card until somebody
        // turned the wheel.
        //
        // Asked of the geometry rather than of the drag, and asked *here*, which
        // is the one place every ending passes through: the answer is "how far
        // can this column go now", and now is after the drop has been committed
        // and the drag has been taken down.
        if let Some(max_scroll) = self
            .focus_rail_geometry_now(Instant::now())
            .map(|column| column.max_scroll)
        {
            self.window.rail_scroll = self.window.rail_scroll.min(max_scroll);
        }
        // J117 in reverse: the pointer stops being pinned the instant the hand
        // is empty, and takes back the shape of whatever it is now over.
        self.apply_pointer_cursor();
        // Hover was frozen at "nothing" for the whole gesture; the pointer has
        // not moved, but what is under it has.
        if let Some(position) = self.window.pointer_position {
            self.update_chrome_hover(position)?;
        }
        // Taking the ghost down is an overlay change, and on the frame a pane
        // drag ends it is the *only* change there is — which `refresh_chrome`
        // reports, because it owns the overlay's rebuild too.
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// Route a press onto seat chrome. Returns whether the button was consumed.
    fn chrome_mouse_input(
        &mut self,
        state: ElementState,
        button: MouseButton,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        // `BT_MOUSE_TRACE`: the chrome's own answer about this point, read once
        // and only when a trace is open. Reported at every exit that *takes* the
        // event, because "the chrome ate the release" and "which of its twenty
        // arms ate it" are two different findings and only the second one names
        // a place to look.
        let traced_target = mouse_trace::is_on().then(|| self.chrome_target_at(position));
        if button == MouseButton::Middle {
            if state == ElementState::Pressed
                && let Some(seats::ChromeTarget::Tab(index)) = self.chrome_target_at(position)
            {
                // Closing a tab with the wheel is not the first half of anything.
                self.window.tab_clicks.interrupt();
                self.close_tab(index)?;
                self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=middle-close-tab state={state:?} button={button:?} target={traced_target:?}"));
                return Ok(true);
            }
            let taken = matches!(
                self.chrome_target_at(position),
                Some(seats::ChromeTarget::Tab(_))
            );
            self.mouse_trace(|| format!("chrome_mouse_input taken={} at=middle-on-tab state={state:?} button={button:?} target={traced_target:?}", u8::from(taken)));
            return Ok(taken);
        }
        if button != MouseButton::Left {
            return Ok(false);
        }
        if state == ElementState::Released {
            let target = self.chrome_target_at(position);
            // A release no capture owned ends no gesture, and it is not the
            // second half of a double click on a pane head (J99).
            self.window.pane_head_clicks.interrupt();
            let taken = target.is_some();
            self.mouse_trace(|| format!("chrome_mouse_input taken={} at=release-target-is-some state={state:?} button={button:?} target={target:?}", u8::from(taken)));
            return Ok(taken);
        }
        // **Asked again after a blur**, which is why it is not `let`: closing
        // the name editor can change the chrome the press was measured against.
        // The case that made it necessary is a new entry's box (0.3) — its row
        // is in the tree while the box is open and gone the moment the box
        // closes, so every row under it moves up one and a press below the box
        // would land on the row above the one under the pointer. The tab strip
        // and the preview head have a milder version of the same thing (a box
        // sized to its draft, a name that comes back), so the re-ask is
        // unconditional rather than a special case for the tree.
        let mut target = self.chrome_target_at(position);
        // **Whether the row this press named went with the name editor it
        // closed** (D4). Declared out here because the answer is reached inside
        // the rename guard and spent below the blur's other orderings.
        let mut row_gone = false;
        // **A press on a player, before P149 takes the card away** (route B
        // slice ②; §7.44 ②). Two gestures live here and both have to out-rank
        // the dismissal below: the play mark on a float's or a card's picture,
        // and every control on a bar that is up. A card dismissed first would be
        // a card whose own play mark could never be pressed — which is exactly
        // the *「能动的就动」* the ruling asked for, defeated by an ordering.
        if self.press_video_at(position)? {
            self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-video state={state:?} button={button:?} target={target:?}"));
            return Ok(true);
        }
        // **P149 — the glance is gone on press**, whatever the press turns out to
        // mean and before it means it. A card that survived the button going
        // down would be standing over the pane the press just opened.
        if self.hide_file_peek() && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        // A press that lands on something other than a row leaves no row press
        // behind. The arms below that *are* rows arm their own, after this.
        self.drop_row_press();
        // D40, above the router and consuming nothing: every press inside a pane
        // moves the layout focus there, whatever else the press goes on to mean.
        // Above the rename guard too — clicking into another pane is a blur, and
        // a blur that committed the editor still landed in that pane.
        self.focus_pane_at(position)?;
        // Blur commits, and blur is every press that is not inside the editor
        // (J102; mock-up 5898 `input.addEventListener("blur", () => finish(true))`,
        // which the browser fires on `pointerdown`, before the press does
        // anything else — so this guard stands above the whole router for the
        // same reason).
        //
        // **Ruling.** The editor's own extent is the *whole tab body*, not a
        // sub-box inside it. The mock-up stops propagation on the `<input>`
        // (5899) and the input is only part of the tab; but its central claim is
        // that "the editor is the tab" (376-378), and honouring that means the
        // tab's padding and its mark belong to the editor too. The alternative
        // is a strip of pixels inside the tab you are typing in where a click
        // silently commits, which is the kind of edge nobody discovers on
        // purpose. The `×` and the pin stay buttons — they are the two things in
        // the tab that were never the title.
        if let Some(editor) = self.window.rename.as_ref() {
            // **The editor's own extent**, whichever surface is holding it: the
            // tab body for a tab's name, the head's name run for a file's. A
            // press inside it is consumed whole — no drag armed, no click
            // recorded, no second entry — and a press anywhere else is a blur.
            let editing = match &editor.subject {
                RenameSubject::Tab(_) => self
                    .window
                    .rename
                    .as_ref()
                    .and_then(|editor| {
                        self.window
                            .tabs
                            .iter()
                            .position(|tab| Some(tab.id) == editor.tab())
                    })
                    .map(seats::ChromeTarget::Tab),
                // **This tab's head or no head** (§7.12 ⓑ): the editor lives on
                // the window and the chrome it is drawn in is the front tab's,
                // so a draft left open on a pane of another tab names no target
                // here — exactly as a float's head does not.
                RenameSubject::PreviewName {
                    surface: PreviewSurface::Seat(leaf),
                    ..
                } if leaf.tab == self.id => Some(seats::ChromeTarget::PreviewName(leaf.seat)),
                // A float's head is not chrome, so there is no target that can
                // be inside it and every press out here is a blur.
                RenameSubject::PreviewName { .. } => None,
                // **The address field is its own cell since 2026-08-24**, one
                // row under the name it used to be. The sentence is unchanged
                // and only the target moved: a press inside the field puts a
                // caret, and a press anywhere else — the page below very much
                // included — is a blur that commits.
                //
                // **And not while the page it is about has been torn off**
                // (§7.7 ⑩ 欠账, 2026-08-25). A floated page keeps the `LeafId`
                // of the seat it was popped out of, and that seat number can
                // still exist in this tab wearing something else entirely — so
                // an arm that asked only which tab the leaf named would hand
                // back a rectangle in the tree for a field standing in a window
                // over it. The name cell's arm above says the same thing about
                // the same window: a float is not this tab's chrome, and every
                // press out here is a blur.
                RenameSubject::WebAddress { leaf }
                    if leaf.tab == self.id && self.float_holding_the_page(*leaf).is_none() =>
                {
                    Some(seats::ChromeTarget::PreviewAddress(leaf.seat))
                }
                // A draft left open on a pane of another tab names no target in
                // this tab's chrome, which is the sentence the file name's own
                // arm makes two lines up.
                RenameSubject::WebAddress { .. } => None,
                // **B5 — the crumb's box is a segment of the rail** (user ruling
                // 2026-08-25). The same sentence the two above make: a press
                // inside it puts a caret, a press anywhere else is a blur that
                // commits, and a draft left open on another tab's pane names no
                // target in this tab's chrome.
                RenameSubject::PreviewCrumb {
                    surface: PreviewSurface::Seat(leaf),
                    ..
                } if leaf.tab == self.id => self.window.rename.as_ref().and_then(|_| {
                    let depth = self
                        .preview_rail_path(PreviewSurface::Seat(*leaf))
                        .map(|path| crumb_segments(&path).len())?
                        .checked_sub(1)?;
                    Some(seats::ChromeTarget::PreviewCrumb {
                        seat: leaf.seat,
                        depth,
                    })
                }),
                RenameSubject::PreviewCrumb { .. } => None,
                // **A tree row's box is the row** (B5). `ChromeTarget::FilesRow`
                // is keyed by the row's *index*, and the editor is keyed by the
                // row's stable key, so the two are matched by asking the live
                // tree where that key currently is — the tree can grow under an
                // open box, and an index remembered from the press would be a
                // different row by the time the next press lands.
                RenameSubject::FilesRow { leaf, key } if leaf.tab == self.id => {
                    let (seat, key) = (leaf.seat, key.clone());
                    self.files_trees(Instant::now())
                        .get(&seat)
                        .and_then(|tree| tree.rows.iter().position(|row| row.key == key))
                        .map(|index| seats::ChromeTarget::FilesRow { seat, index })
                }
                RenameSubject::FilesRow { .. } => None,
                // **And the box a new entry is being named in is a row too**
                // (0.3), found the same way and for the same reason — the tree
                // can grow underneath it, so where the pending row *is* has to
                // be asked of the tree that is on the glass rather than
                // remembered.
                RenameSubject::FilesNew { leaf, .. } if leaf.tab == self.id => {
                    let seat = leaf.seat;
                    self.files_trees(Instant::now())
                        .get(&seat)
                        .and_then(|tree| tree.edit.as_ref().map(|edit| edit.at))
                        .map(|index| seats::ChromeTarget::FilesRow { seat, index })
                }
                RenameSubject::FilesNew { .. } => None,
            };
            if editing.is_some() && target == editing {
                // "编辑器内的按下/双击不触发拖拽或再次进入编辑" (J103): the press
                // is consumed whole — no promise armed, no click recorded.
                self.window.tab_clicks.interrupt();
                self.window.preview_name_clicks.interrupt();
                // **And the caret goes where the press is** (0.4.9 plan row 179): consumed
                // whole is not ignored — the press is the editor's, and what it does to the
                // draft is a caret at the seam under the pointer and the drag that follows.
                let subject = self
                    .window
                    .rename
                    .as_ref()
                    .map(|editor| editor.subject.clone());
                if let Some(subject) = subject {
                    self.press_field(crate::runtime::pointer::FieldDrag::Name(subject), position)?;
                }
                self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-in-rename-editor state={state:?} button={button:?} target={traced_target:?}"));
                return Ok(true);
            }
            // **The row is resolved to an identity before the editor is
            // finished, and dispatched to by that identity afterwards** (D4 of
            // the 2026-09-11 review).
            //
            // Re-asking the chrome after the blur is right — the list really is
            // a different list, because the pending row went with the box — but
            // re-asking it *at the same pixels* re-decides the reader's choice:
            // every row under the box moves up one row height, so the press
            // landed on the row that moved into the space, and `press_files_row`
            // selected or unfolded it. The same thing happens on a successful
            // blur-commit that sorts the new row elsewhere, and on a rename that
            // re-sorts.
            //
            // Re-deriving an *index* is necessary. Re-deriving the *choice* is
            // not, and this is the difference between the two.
            let pressed = pressed_row_identity(target, &self.files_tree_contents());
            self.finish_rename(RenameExit::Blur)?;
            match press_after_blur(pressed, &self.files_tree_contents()) {
                PressAfterBlur::AskAgain => target = self.chrome_target_at(position),
                PressAfterBlur::Row(seat, index) => {
                    target = Some(seats::ChromeTarget::FilesRow { seat, index });
                }
                // The row the reader pressed left with the editor. Nothing else
                // is entitled to the press — but it is **spent** below rather
                // than here, so that the blur's own two orderings still run: the
                // pane focus this press moved, and the page it took the keyboard
                // away from.
                PressAfterBlur::Gone => {
                    target = None;
                    row_gone = true;
                }
            }
        }
        // Blur is every press that is not inside the editor — the same sentence
        // the rename guard above makes, and the same reason: a surface that kept
        // the keyboard after you clicked somewhere else is a surface that eats
        // the next thing you type.
        // The surface that holds the keyboard keeps it only while the press is
        // inside *that* surface's body: a press in the preview beside it is a
        // press somewhere else, exactly as a press on the rail is.
        if let Some(focused) = self.preview_edit_focus()
            && self.preview_edit_body(position).map(|(surface, _)| surface) != Some(focused)
        {
            // **And the page it was standing in renders again** (owner's ruling
            // 2026-09-10, reversing T5 ③'s "leaving is `Esc` and nothing else").
            // See [`Self::leave_preview_page`]: this is the third of its three
            // gestures, and the caret stays where it was.
            self.leave_preview_page(focused);
            self.repaint_preview()?;
        }
        // **And now the press the closed editor took with it** (D4). The row it
        // named is not in the list any more; no row that moved into its place
        // inherits it, and neither does the terminal underneath.
        if row_gone {
            self.window.tab_clicks.interrupt();
            self.window.preview_name_clicks.interrupt();
            self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-row-gone-with-editor state={state:?} button={button:?} target={traced_target:?}"));
            return Ok(true);
        }
        let Some(target) = target else {
            // Not on chrome, but possibly not on a terminal either — a press in a
            // preview's body belongs to that seat and must not reach the grid
            // underneath it. Asked of the pane the press actually landed in, so
            // every terminal leaf answers for itself; see [`press_reaches_no_grid`]
            // for the primary-seat version this replaced and what it cost.
            self.window.tab_clicks.interrupt();
            // **The window's own drag handle, before anything under it** (M3-3,
            // owner ruling 2026-09-12, widened 2026-09-13 — §13.11 ⑥). The
            // handle is every pixel of the title bar that is not one of Folio's
            // own boxes, and picking the window up by it is what every title bar
            // on every platform does.
            //
            // It is answered here, in the arm for a press that named no chrome,
            // because that is precisely what it is: the complement of every box
            // this window draws up there. On Windows the press never arrives —
            // the frame answers `HTCAPTION` and the OS starts the move before
            // winit sees anything — so this arm is reached only where the
            // platform hands the press to the application, and the door it calls
            // refuses on the platform where it cannot be right.
            //
            // **A press and not only a drag.** What the door does with it is
            // the platform's business: one click picks the window up, two do
            // whatever the reader has asked a title bar's double click to do.
            //
            // Reported and not propagated: a press the platform would not act
            // on is a window that stayed still, which is worth a line and not a
            // killed press.
            if seats::title_bar_drag_point(
                self.window
                    .renderer
                    .presentation_geometry()
                    .swapchain_size
                    .0 as f32,
                self.window.renderer.scale_factor() as f32,
                self.platform_chrome(),
                self.window.tabs.len(),
                self.window.tab_scroll,
                self.rail_posture(),
                self.is_quake_window(),
                position.x,
                position.y,
            ) {
                if let Err(reason) = press_owned_title_bar(&self.window.custom_window_frame) {
                    crate::diagnostics::stderr_line(reason);
                }
                self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-title-bar state={state:?} button={button:?} target={traced_target:?}"));
                return Ok(true);
            }
            // **And a terminal pane's, on exactly those terms** (P2-9 slice 1).
            // The lane is the outermost band a terminal pane has; a press in it
            // was never a press on the cells it stands beside, and answering it
            // here — above `press_reaches_no_grid` and therefore above both the
            // selection drag and the child's own mouse tracking — is what makes
            // the two true at once: the pane does not select text while the
            // thumb is being dragged, and a full-screen mouse-reporting program
            // does not swallow the bar (§7.1.5f's own ordering: a target this
            // window recognises comes before the program's tracking).
            if self.press_terminal_thumb(position)? {
                self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-terminal-thumb state={state:?} button={button:?} target={traced_target:?}"));
                return Ok(true);
            }
            // **And the foot's mark, on the same terms with one clause more.**
            // Standing here buys the same two things it buys the lane above: no
            // selection begins under a drag of it, and a mouse-reporting program
            // does not swallow it. What it must not buy is the rest of the last
            // row, and it does not: the mark answers for the pixels it is drawn
            // on and only while it is drawn on them, so every press this declines
            // — every press on the reader's own prompt — falls through to the
            // grid exactly as it did before there was a bar down here.
            if self.press_terminal_column_thumb(position)? {
                self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-terminal-column-thumb state={state:?} button={button:?} target={traced_target:?}"));
                return Ok(true);
            }
            // **Then the preview body's ladder** ([`PreviewBodyRung`], 0.4.4
            // ticket 42): the body's own bar, a wide block's bar, a picture, the
            // edit surface and a rendered page, in that order and through the one
            // function a float's body press walks too. Below the terminal's two
            // bars rather than between them and the body's: a seat is a terminal
            // or a preview and never both, so no point is claimed by one of each
            // and the order between the two kinds decides nothing.
            if let Some(rung) = self.press_preview_body_ladder(position)? {
                let station = rung.trace_name();
                self.mouse_trace(|| format!("chrome_mouse_input taken=1 at={station} state={state:?} button={button:?} target={traced_target:?}"));
                return Ok(true);
            }
            return Ok(press_reaches_no_grid(
                &self.seat_layout,
                position.x,
                position.y,
                |seat| self.sessions.contains_key(&seat),
            ));
        };
        match target {
            seats::ChromeTarget::Divider(split) => {
                let Some(slot) = self
                    .seats
                    .split_slots(&self.seat_layout)
                    .into_iter()
                    .find(|slot| slot.id == split)
                else {
                    self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-divider-no-slot state={state:?} button={button:?} target={traced_target:?}"));
                    return Ok(true);
                };
                // **Which seam this is, decided once and from the tree** (F66).
                // A split with a bare fixed column on one side has no ratio worth
                // dragging — its width is pixels — so the grip is chosen here,
                // by the same reading `bt-layout::apply` will use to commit it.
                // Deciding per frame instead would let a mid-gesture re-solve
                // change the verb under the hand.
                let metrics = self.seat_metrics();
                let grip = match self.seats.fixed_column_of_split(&metrics, split) {
                    Some((column, leading)) => DividerGrip::FixedExtent {
                        leading,
                        // The width it is wearing right now, which is what Esc
                        // owes. A column that has never been dragged is sitting
                        // on its kind's opening width, and saying so explicitly
                        // is what makes the rollback total.
                        origin: self
                            .seats
                            .fixed_extent_of(column)
                            .unwrap_or(bt_layout::FILES_W),
                    },
                    None => {
                        let Some(origin) = self
                            .seats
                            .tree()
                            .ratios()
                            .into_iter()
                            .find_map(|(id, ratio)| (id == split).then_some(ratio))
                        else {
                            self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-divider-no-ratio state={state:?} button={button:?} target={traced_target:?}"));
                            return Ok(true);
                        };
                        DividerGrip::Ratio(origin)
                    }
                };
                self.latch_divider_drag(DividerDrag {
                    split,
                    dir: slot.dir,
                    grip,
                });
                self.window.seat_pointer.dragging = Some(split);
                self.apply_pointer_cursor();
                if self.refresh_chrome() {
                    self.present_chrome_change()?;
                }
            }
            seats::ChromeTarget::CollapseBar(seat) => {
                // §2.6.3: clicking a collapsed bar expands it, by promoting it
                // to the focus — W2 then makes it the last seat to fall, and
                // the concession chain gives it the room by itself. Keyboard
                // focus does not move; v1 keeps that on the terminal.
                //
                // §2.6.3 asks for three ways in and this is one of them. The
                // other two are recorded rather than approximated:
                //
                // * *Tab-reachable, Enter to expand.* There is no chrome focus
                //   ring in this build at all — `Tab` is forwarded to the PTY as
                //   a byte (`input.rs`), which is the correct behaviour while the
                //   terminal owns the keyboard. A ring is a window-wide decision
                //   about who owns `Tab` and in what order, not a thing one bar
                //   may invent for itself; it belongs with D45/O173, the
                //   still-open ruling on whether this product has *any* keyboard
                //   route between panes.
                // * *Selectable from the command palette.* There is no command
                //   palette. `Ctrl+Shift+P` is deliberately kept clear for it
                //   (see the dev-only chord below), and O166 already records that
                //   the palette has no pane entries of any kind to be consistent
                //   with.
                //
                // Both are keyboard reach, and a bar that can only be clicked is
                // exactly as reachable as every other pane in this build — which
                // is the honest statement of where the gap is: it is not the
                // collapsed bar's, it is the whole block's.
                if self.seats.set_focus(seat) {
                    self.apply_window_min_inner_size()?;
                    self.commit_seat_geometry()?;
                }
            }
            // D40's focus move is done for every press in the pane by
            // `focus_pane_at` above the router. What the head adds is J118: it is
            // the pane's handle, so the press arms the six pixels and waits.
            //
            // Nothing is consumed and nothing is shown. A press on a head that
            // never travels is a press that meant "put me in this pane", which
            // has already happened — so arming costs the click nothing, and that
            // is exactly the mock-up's shape (`pointerdown` → `startDrag`, with
            // the ordinary click handler left to run, 5835-5840).
            seats::ChromeTarget::PaneHeader(seat) => {
                self.drop_tab_press();
                self.latch_pane_press(PanePress {
                    seat,
                    latch: DragLatch::new(position),
                });
            }
            // I102/I105: one verb for every kind of leaf. A files pane has no
            // session to clear, which is the whole of what `closeFilesPane =
            // closePane` means (mock-up 3579).
            seats::ChromeTarget::PaneClose(seat) => {
                self.window.tab_clicks.interrupt();
                self.close_pane(seat)?;
            }
            // H77: a click on the folder **tears off** a pinned window. The
            // press does not arm the head as a drag handle the way `FilesRoot`
            // does — a control that both opens a window and starts a pane drag
            // is one gesture with two meanings, and the mock-up returns out of
            // `pointerdown` on this button for exactly that reason (5870).
            seats::ChromeTarget::PaneFiles(seat) => {
                self.window.tab_clicks.interrupt();
                let leaf = LeafId {
                    tab: self.window.tabs[self.window.active_tab].id,
                    seat,
                };
                self.press_float_trigger(float::FloatTrigger::Pane(leaf))?;
            }
            seats::ChromeTarget::PaneFloat(seat) => {
                self.window.tab_clicks.interrupt();
                self.undock_files_column(seat)?;
            }
            // The `⌄` (user rulings, 2026-08-15 and 2026-08-16). Its own arm
            // rather than a sub-case of the header's, which is also what keeps
            // it out of the drag: this arm never touches `pane_press`, so the
            // six pixels of travel that would begin a tear-out are never armed
            // here.
            //
            // A **toggle**, which is the second half of the `⌄` grammar: a rest
            // of 250ms has usually already opened this menu by the time a hand
            // that travelled here presses, so a press that only ever opened
            // would be a press that did nothing. The strip's `⌄` has always
            // toggled; this now does too, through the same policy.
            //
            // **And the menu a press opens is pinned** (owner ruling 2026-09-23:
            // 「直接点按钮=钉住」): it stays when the hand leaves, until Esc, a
            // press elsewhere or a second press on this `⌄`.
            seats::ChromeTarget::PaneMenu(seat) => {
                self.window.tab_clicks.interrupt();
                self.toggle_pane_menu(seat)?;
                self.pin_the_chevron_menu_a_press_opened(Popup::Pane);
            }
            seats::ChromeTarget::FilesRow { seat, index } => {
                self.window.tab_clicks.interrupt();
                // P81, in the mock-up's own order: the row is armed as a drag
                // source *and* pressed. Arming first, because `press_files_row`
                // can unfold a directory and rebuild the list under the very
                // index this is about.
                self.arm_row_press(RowHost::Column(seat), index, position);
                self.press_files_row(seat, index)?;
            }
            // B24 — the strip is one button and pressing it hands the folder to
            // Explorer. It breaks a click chain for the same reason `.close` and
            // `.pin` do: a chain of clicks on a button is a chain of button
            // presses, not the beginning of a rename somewhere else.
            seats::ChromeTarget::FilesFoot(seat) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.reveal_files_root(seat)?;
            }
            // The switch. A press on the half you are already on does nothing,
            // which falls out of `set_files_view` rather than being checked here.
            seats::ChromeTarget::FilesSeg { seat, view } => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.set_files_view(seat, view)?;
            }
            // A Git row's body, which is a verb as of G-3: a changed file opens
            // its diff in the preview seat (mock-up 7974, `openDiffPreview`), a
            // commit turns its file list over (R15). It breaks a click chain for
            // `.files-foot`'s reason — this is a press on a control, not the
            // beginning of a gesture somewhere else.
            seats::ChromeTarget::GitRow { seat, index } => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_git_row(seat, index)?;
            }
            seats::ChromeTarget::GitGraphRow { seat, index } => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_graph_row(self.preview_here(seat), index)?;
            }
            // The toolbar's four controls (T1). A click chain is broken for
            // `.files-foot`'s reason: a chain of clicks on a button is a chain of
            // button presses and never the beginning of a gesture elsewhere.
            seats::ChromeTarget::GitGraphTool { seat, tool } => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_graph_tool(self.preview_here(seat), tool)?;
                // A press in the search field puts the caret there too (0.4.9 plan row 180).
                if matches!(tool, crate::git_graph::GraphTool::Search) {
                    self.press_graph_search(self.preview_here(seat), position)?;
                }
            }
            // A part of the open row's detail block (v2 ②). It breaks a click
            // chain for `.files-foot`'s reason — a chain of clicks on a button is
            // a chain of button presses — and it never reaches `press_graph_row`,
            // because a press on a control is not a press on the list.
            seats::ChromeTarget::GitGraphDetail { seat, part, .. } => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_graph_detail(self.preview_here(seat), part)?;
            }
            seats::ChromeTarget::GitAct { seat, index, act } => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.press_git_act(seat, index, act)?;
            }
            // The one way out of a file this window cannot show. It breaks a
            // click chain for `.files-foot`'s reason: a chain of clicks on a
            // button is a chain of button presses.
            seats::ChromeTarget::PreviewOpenButton(_) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.open_preview_externally()?;
            }
            // The three tools. Each breaks a click chain for `.files-foot`'s
            // reason — a chain of clicks on a button is a chain of button
            // presses — and none of them arms the head as a drag handle: the
            // mock-up returns out of `pointerdown` on `.pv-tool` (5874) exactly
            // as it does on `.pane-files`, and here that is expressed by simply
            // not arming.
            seats::ChromeTarget::PreviewSave(_) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.save_preview()?;
            }
            // **The seat this button is drawn on, and not whichever pane holds
            // the keyboard** (real-machine defect, 2026-08-26). It threw the id
            // away and asked `preview_keyboard_surface`, which was survivable
            // while `</>` lived on the head of a markdown pane — pressing a
            // pane's head is what gives that pane the keyboard, so the two
            // answers were the same one often enough. A page's row ends that:
            // pressing a button on a browser's address row does not move the
            // keyboard into that seat, so the flip landed on some other
            // surface's pane while the row that was pressed went on drawing
            // `</>`. Every other control on this row already asks
            // `preview_here(seat)` — see `PreviewBrowser` and `PreviewDevTools`
            // directly below — and this is that sentence finished.
            // **Stop, and put the frame back** (user ruling 2026-08-27; §7.23
            // ⑩). See [`Self::stop_video_on`].
            seats::ChromeTarget::PreviewStop(seat) => {
                self.stop_video_on(PreviewSurface::Seat(self.leaf_here(seat)))?;
            }
            seats::ChromeTarget::PreviewFlip(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Flip)?;
            }
            seats::ChromeTarget::PreviewBrowser(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Browser)?;
            }
            // A page's four, and the one verb on the card a failed page shows
            // (§7.7 ②, ④). Each goes through the verb the chord goes through, so
            // a button and a key are two doors onto one room.
            seats::ChromeTarget::PreviewBack(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Back)?;
            }
            seats::ChromeTarget::PreviewForward(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Forward)?;
            }
            seats::ChromeTarget::PreviewReload(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Reload)?;
            }
            // **Not one of the rail's**: the developer tools stayed on the head,
            // in the one verb slot a content class gets (§7.7 ②).
            seats::ChromeTarget::PreviewDevTools(seat) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                let surface = self.preview_here(seat);
                self.run_web_head_verb(surface, WebHeadVerb::DevTools)?;
            }
            seats::ChromeTarget::PreviewFaultVerb(seat) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.run_web_fault_verb(seat)?;
            }
            // **The download sheet's `×` never arrives here**, and the arm is
            // written to say so rather than to route it: the sheet claims every
            // press inside itself in [`Self::press_web_sheet`], which runs
            // above this router, and the target reaches the window only as a
            // hover. Routing it a second time from here would be the two-doors-
            // onto-one-press this module keeps out.
            seats::ChromeTarget::PreviewSheetClose(_) => {}
            seats::ChromeTarget::PreviewLock(seat) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.toggle_preview_lock(seat)?;
            }
            seats::ChromeTarget::PreviewPopOut(seat) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.pop_out_preview(seat)?;
            }
            seats::ChromeTarget::PreviewFoot(seat) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                self.reveal_preview_file(seat)?;
            }
            // ── the rail (user ruling 2026-08-24) ───────────────────────────
            //
            // Each breaks a click chain for `.files-foot`'s reason — a chain of
            // clicks on a button is a chain of button presses — and none of them
            // arms a drag: this row is not a drag handle, so there is nothing to
            // decline.
            //
            // **A press on the address is a caret in it**, and the field it
            // opens is the very one `Ctrl+L` opens: `open_web_address_on` is the
            // one door, so a URL typed after a click and one typed after the
            // chord cannot be seeded differently.
            seats::ChromeTarget::PreviewAddress(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Address)?;
                self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-preview-address state={state:?} button={button:?} target={traced_target:?}"));
                return Ok(true);
            }
            seats::ChromeTarget::PreviewAddressCopy(seat)
            | seats::ChromeTarget::PreviewPathCopy(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Copy)?;
            }
            seats::ChromeTarget::PreviewCrumb { seat, depth } => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Crumb(depth))?;
            }
            seats::ChromeTarget::PreviewCrumbFold(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Fold)?;
            }
            seats::ChromeTarget::PreviewOpenWith(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::OpenWith)?;
            }
            seats::ChromeTarget::PreviewRail(seat) => {
                let surface = self.preview_here(seat);
                self.press_preview_rail(surface, seats::PreviewRailPart::Band)?;
            }
            // The name is a button **and** part of the drag handle, which is
            // `FilesRoot`'s own arrangement and the mock-up's: `.pv-name` is not
            // on the exclusion list at 5874. Arming costs the click nothing, and
            // not arming would make the one pane in the window whose head cannot
            // be grabbed by its name.
            seats::ChromeTarget::PreviewName(seat) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                // **THE SECOND CLICK OF A PAIR OPENS THE EDITOR** (user ruling
                // 2026-08-19). The first has already opened the switcher on a
                // pane holding several files, which is why the editor closes it
                // on the way in — the mock-up's own note, and the reason the
                // pair is counted rather than inferred from what the first click
                // did.
                if self
                    .window
                    .preview_name_clicks
                    .register(seat, Instant::now())
                    == TabClick::Double
                {
                    self.close_preview_menu()?;
                    // **A page's title is not a door any more** (user ruling
                    // 2026-08-24). This cell used to be seeded two ways by one
                    // gesture — a file's name into the rename editor, a page's
                    // title into the address — on the argument that the cell
                    // *was* the address. The ruling retired that: the name is
                    // the document's title and the address has a row of its
                    // own, so there is nothing here for a second click on a page
                    // to open. A title is not editable, and offering to edit it
                    // would be offering to rename somebody else's document.
                    if !self.seat_holds_a_page(seat) {
                        self.open_preview_rename(seat)?;
                    }
                    self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-preview-name-double state={state:?} button={button:?} target={traced_target:?}"));
                    return Ok(true);
                }
                self.latch_pane_press(PanePress {
                    seat,
                    latch: DragLatch::new(position),
                });
                // **A single press opens the switcher only when there is one to
                // open.** The name answers the pointer on every head now (it is
                // how the editor is reached), and a pane holding one buffer has
                // nothing to switch to — a menu of one file is a menu about
                // nothing.
                if self.preview_head_tools(seat).switcher {
                    self.toggle_preview_menu(seat)?;
                }
            }
            // **The text-size mark is the `text-actual-size` verb** (ticket 37): the pane goes
            // back to 100 % through the one door every other size gesture takes.
            seats::ChromeTarget::PaneTextSize(seat) => {
                self.window.tab_clicks.interrupt();
                self.step_pane_text_scale(seat, TextStep::Actual, 1)?;
            }
            seats::ChromeTarget::FilesRoot(seat) => {
                self.window.tab_clicks.interrupt();
                self.window.files_row_clicks.interrupt();
                // The head is still armed as a drag handle underneath — B17: the
                // press means "maybe I am about to move this pane", and the
                // click that never travels means "change this folder". Arming
                // costs the click nothing, and not arming would make the one
                // pane in the window whose head cannot be grabbed by its name.
                self.latch_pane_press(PanePress {
                    seat,
                    latch: DragLatch::new(position),
                });
                self.toggle_root_menu(seat)?;
            }
            seats::ChromeTarget::Tab(index) => self.press_tab(index, position)?,
            // J99: "`.close`/`.pin` 上的双击不算(那是两次按钮点击)". Neither
            // records a click, so neither can be half of a rename — and both
            // break a chain that was already running.
            seats::ChromeTarget::TabClose(index) => {
                self.window.tab_clicks.interrupt();
                self.close_tab(index)?;
            }
            // F61 — the pin stands in the `×`'s slot, so unpinning is exactly
            // where you already are.
            seats::ChromeTarget::TabPin(index) => {
                self.window.tab_clicks.interrupt();
                self.toggle_pin(index)?;
            }
            // **The speaker takes you to the sound and does not silence it**
            // (user ruling 2026-08-27; §7.23 ⑩). A mute here would be a
            // second, invisible piece of state — a tab that is playing and
            // muted looks exactly like a tab that is paused, and the only way
            // back is to find the same small glyph again. What the reader wants
            // when they hear something they did not expect is to *see* it, and
            // the controls that stop it are the ones under the video, where
            // they have been all along.
            //
            // `interrupt()` for the pin's own reason (J99): two presses on a
            // button in a tab's row are two button presses and never half a
            // rename.
            seats::ChromeTarget::TabSpeaker(index) => {
                self.window.tab_clicks.interrupt();
                self.activate_tab(index, false)?;
            }
            // **The play button, in the middle of a video's first frame**
            // (§7.23 ⑩) — see [`Self::play_video_on`], which is where every
            // reason it can decline is written down.
            seats::ChromeTarget::PreviewPlay(seat) => {
                self.play_video_on(PreviewSurface::Seat(self.leaf_here(seat)))?;
            }
            // H77: the click tears the peek off into a pinned window. **H78 is
            // the `interrupt()`** — the mock-up spells it out at 5800-5802:
            // "double-clicking the peek icon is two pin-toggles, not *and now
            // rename the tab*". It is the same rule `.close` and `.pin` above
            // are held to, and it holds here for the same reason: a chain of
            // clicks on a button is a chain of button presses, and rename lives
            // on the tab body alone.
            seats::ChromeTarget::TabFiles(index) => {
                self.window.tab_clicks.interrupt();
                let Some(id) = self.window.tabs.get(index).map(|tab| tab.id) else {
                    return Ok(false);
                };
                self.press_float_trigger(float::FloatTrigger::Tab(id))?;
            }
            seats::ChromeTarget::NewTab => {
                self.window.tab_clicks.interrupt();
                self.new_tab()?;
            }
            // Pinned by the press that opened it, as the pane head's `⌄` is.
            seats::ChromeTarget::NewTabMenu => {
                self.toggle_profile_menu()?;
                self.pin_the_chevron_menu_a_press_opened(Popup::Profile);
            }
            // **The gear on the summoned terminal opens its own page** (§7.54e ⑤,
            // user ruling 2026-09-05: 「快捷终端窗上的齿轮直接打开这一栏」). Every
            // other window's gear opens `General`, which is the dialog's own
            // resting page; this window is the one surface in the product whose
            // reader is *inside the thing the page is about*, and a gear that
            // landed them on `General` would be asking them to go and find it.
            //
            // Through `open_settings_on_row`, which is the door the icon's menu
            // used and the door a keyboard walk uses: it opens the dialog if it is
            // shut, turns to the row's own category and scrolls the row into view.
            // A second way of opening this dialog on a page would be a second set
            // of rules about what "open the settings" means.
            //
            // **A marked gear opens the marked row** (0.4.6 T-GEAR-MARK-LANDS;
            // owner, 2026-09-27: 「齿轮上有个小标记,但点进去又没显示标记在哪里」).
            // While the gear wears the update mark, the press lands on `General`
            // with the update row scrolled into view — through the same door —
            // so the reader is shown the row the dot was about, wearing the same
            // dot. An unlit gear opens the dialog exactly as it always has.
            seats::ChromeTarget::Settings => {
                if self.is_quake_window() {
                    self.open_settings_on_row(settings::SettingsRow::QuakeHotkey)?;
                } else if update::gear_mark_is_lit(&self.app.update_job) {
                    self.open_settings_on_row(settings::SettingsRow::AboutVersion)?;
                } else {
                    self.toggle_settings_panel()?;
                }
            }
            seats::ChromeTarget::PanelToggle => self.toggle_rail_collapsed()?,
            seats::ChromeTarget::Minimize => {
                minimize_owned_window(&self.window.window)?;
            }
            seats::ChromeTarget::Maximize => {
                self.window
                    .window
                    .set_maximized(!self.window.window.is_maximized());
            }
            seats::ChromeTarget::CloseWindow => {
                self.request_window_close(bt_platform::close_road::OwnCloseRoad::CaptionButton)
                    .context("request self-drawn caption close")?;
            }
            // **The rail, on none of its controls.** Nothing happens, and the
            // `Ok(true)` below is the whole point of the arm: the press was
            // *taken*, so it does not fall through to a pane the rail is drawn
            // on top of. See [`seats::ChromeTarget::RailBody`].
            seats::ChromeTarget::RailBody => {}
        }
        self.mouse_trace(|| format!("chrome_mouse_input taken=1 at=press-routed state={state:?} button={button:?} target={target:?}"));
        Ok(true)
    }

    /// **One line into `BT_MOUSE_TRACE`, stamped with this window** — the door
    /// every station of a click's road writes through.
    ///
    /// Behaviourally inert by construction: it takes `&self`, it returns nothing,
    /// and the closure it is handed is never called when the gate is shut (see
    /// [`mouse_trace`]). The window id is part of the prefix rather than of every
    /// caller's format string because a two-window session interleaves two
    /// gestures into one file and there would otherwise be no way to unpick them.
    pub(crate) fn mouse_trace(&self, message: impl FnOnce() -> String) {
        let Some(trace) = mouse_trace::global() else {
            return;
        };
        let window = u64::from(self.window.window.id());
        mouse_trace::emit(Some(trace), || format!("window={window} {}", message()));
    }

    /// What the mouse route is, for a trace line that must not need `Debug` on a
    /// boxed selection drag. The kind is the whole of what the forensics ask:
    /// "was a route armed at all, and is it still there when the button comes
    /// up".
    fn mouse_route_name(&self) -> &'static str {
        match self.held_mouse_route() {
            None => "none",
            Some(MouseRoute::Local(_)) => "local",
            Some(MouseRoute::Forward { .. }) => "forward",
            Some(MouseRoute::MathBlock) => "math",
        }
    }

    /// **The cell a gesture already handed to a program stands at** — the
    /// owner pane's own, with the pointer clamped into its body
    /// ([`Self::drag_hit_in_pane`]) and folded onto the live grid the program
    /// sees, as the press was.
    ///
    /// The pane is the route's recorded owner ([`MouseRoute::Forward`]'s
    /// `owner`), never the focused one: a focus moved while the button is held
    /// does not redirect the gesture.
    pub(in crate::runtime) fn forwarded_gesture_hit(
        &self,
        seat: SeatId,
    ) -> Option<bt_render::GridHit> {
        let hit = self.drag_hit_in_pane(seat)?;
        let frame = self.pane_frame(seat)?;
        Some(live_viewport_mouse_hit(frame, hit))
    }

    /// One move of a drag already handed to a program, reported to the pane
    /// that took the press ([`Self::forwarded_gesture_hit`]).
    fn forward_owned_drag_motion(&mut self) -> Result<()> {
        let Some(MouseRoute::Forward { owner, .. }) = self.held_mouse_route().cloned() else {
            return Ok(());
        };
        // A gesture whose shell is gone is owed nothing, and is let go here
        // rather than reported to whatever stands in its place.
        if self.live_paste_target(owner).is_none() {
            self.drop_mouse_route();
            return Ok(());
        }
        let seat = owner.seat;
        let Some(hit) = self.forwarded_gesture_hit(seat) else {
            return Ok(());
        };
        let modes = self.leaf_terminal_modes(seat);
        let Some((sgr, button)) =
            route_forwarded_mouse_motion(self.held_mouse_route(), modes, self.window.modifiers)
        else {
            return Ok(());
        };
        let bytes = input::mouse_bytes(
            sgr,
            button,
            input::MouseProtocolEvent::Motion,
            hit.row,
            hit.column,
            self.window.modifiers,
        );
        self.answer_attention(seat, UserInputKind::MouseMotion);
        self.send_mouse_input_to(seat, &bytes, "forward SGR mouse motion to PTY")?;
        self.note_the_last_report_sent(hit, self.window.modifiers);
        Ok(())
    }

    pub(crate) fn mouse_input(&mut self, state: ElementState, button: MouseButton) -> Result<()> {
        // The road's first station (`BT_MOUSE_TRACE`). Everything a cross-monitor
        // report needs to be settled about the *frame* the click landed in is
        // read here, once, before any router has had the chance to move it: the
        // pointer in physical pixels, the scale the metrics believe, and the two
        // sizes that must agree with each other for a chrome hit rectangle to sit
        // where it is drawn.
        self.mouse_trace(|| {
            let presentation = self.window.renderer.presentation_geometry();
            let inner = self.window.window.inner_size();
            let pointer = self
                .window
                .pointer_position
                .map_or_else(|| "none".to_owned(), |at| format!("{},{}", at.x, at.y));
            format!(
                "mouse_input state={state:?} button={button:?} pointer={pointer} \
                 metrics_scale={} swapchain_size={}x{} inner_size={}x{} route={}",
                self.window.renderer.scale_factor(),
                presentation.swapchain_size.0,
                presentation.swapchain_size.1,
                inner.width,
                inner.height,
                self.mouse_route_name(),
            )
        });
        // **On a Mac, Control+click is the secondary click** (§13.45 ②), and it
        // is made into one here — above every router, below the station that
        // records what the platform actually said. AppKit does not do it for us:
        // a control-click arrives as `mouseDown:` with `buttonNumber` 0, so
        // winit reports a plain left press and the desk's oldest gesture would
        // otherwise begin a selection. One translation at the one door every
        // button event comes through, so that the two ways a Mac makes a
        // secondary press are one press from here on and this window's rule for
        // it is written down once (`right_press_raises_terminal_menu`).
        //
        // Off macOS this is the identity and nothing below it can tell.
        let reported = button;
        let button = input::pressed_button_of_gesture(
            &mut self.window.secondary_press,
            button,
            state,
            self.window.modifiers_held,
            bt_platform::host_platform(),
        );
        if button != reported {
            self.mouse_trace(|| {
                format!("secondary_click state={state:?} reported={reported:?} taken_as={button:?}")
            });
        }
        // **The router walks once for this button** (T-POINTER-CAPTURE R-4), at the
        // point the chrome router answers it from.
        let router_at = button_router_position(
            state,
            self.window.pointer_position,
            self.window.pointer_last_seen,
        );
        if let Some(position) = router_at {
            self.open_pointer_event(position);
        }
        // M142, and ahead of everything: any press at all takes the tip down.
        // Unconditional — not "a press that hits something", not "a left press" —
        // because a tooltip answers "what is this?" and the act of pressing is
        // you saying you already know. The mock-up's listener is the document's
        // for the same reason.
        if state == ElementState::Pressed {
            // **And a press spends a raised hint card** (§7.1.5e′, user ruling
            // 2026-08-25) — the same sentence one line further out: the card
            // asks whether the hand has forgotten something, and a hand that is
            // pressing a button has answered. The press only: a button coming
            // back up is the end of an answer already given, and the modifiers
            // are very often still down under it.
            self.spend_key_hint()?;
            self.hide_tooltip()?;
            // L135 sends the peek the same way and for the same reason: it is a
            // glance, and pressing is you saying you are done glancing.
            self.hide_layout_peek()?;
            // **A press outside the capsule hands the keyboard back — and leaves
            // the capsule up** (§7.1.5d). Those are two separate facts and both
            // are ruled: the field losing focus is what every text box on this
            // platform does when you click elsewhere, and the capsule *staying*
            // is what makes search "a staying state, not a popup" (B80). What
            // you get is B81's second stance, arrived at with the mouse instead
            // of with `F3`.
            //
            // Here rather than beside the capsule's own press arm, because the
            // router returns early for every surface above that arm: a click on
            // the tab strip has to hand the caret back too, and it never reaches
            // the level the capsule is answered at.
            // Asked of the router, so a press on a window or a menu standing
            // over the capsule is a press outside it.
            if self.window.search.is_focused()
                && self
                    .window
                    .pointer_position
                    .is_none_or(|at| self.search_at(at).is_none())
            {
                self.window.search.blur();
                self.after_search_change()?;
            }
            // **And a question strip's field** (`card_ask`, 0.5.0 T-05-MCP-PANE-TOOLS) gives the
            // keyboard back to a press anywhere but on the field itself or its *Answer*, as every
            // text box does; its line stays for when the person clicks back into it.
            if crate::question_card::QuestionFieldHold::holds(self.window.question_field.as_ref()) {
                let on_the_field = self.window.pointer_position.is_some_and(|at| {
                    matches!(
                        self.notice_at(at),
                        Some((
                            _,
                            crate::notice::NoticeElement::Verb(
                                crate::notice::NoticeVerb::QuestionField
                                    | crate::notice::NoticeVerb::QuestionAnswer
                            )
                        ))
                    )
                });
                if !on_the_field {
                    if let Some(hold) = self.window.question_field.as_mut() {
                        hold.holds_keyboard = false;
                    }
                    if self.refresh_overlay() {
                        self.present_chrome_change()?;
                    }
                }
            }
        }
        // **The slot answers every button before any surface does**
        // (T-POINTER-CAPTURE R-5, R-6, R-8), below only the press's window-wide
        // answers above (the tip, the hint card, the peek, the capsule's caret),
        // which any press at all gives. A gesture in progress owns its release,
        // wherever the pointer is and ahead of every surface drawn there — the
        // claims below decide where a gesture *starts* — and while it is held
        // another button goes nowhere, its press and its release, so no menu
        // opens under the hand. A press of the held button proves its release
        // was lost: the stale capture is cancelled first, then this press is
        // routed.
        if self.button_meets_the_slot(state, button, router_at)? {
            return Ok(());
        }
        // The quit card first, in the order it is drawn: every press is
        // swallowed, its own scrim included, and the answer is the application's
        // whichever window it was pressed in.
        if let (Some(layout), Some(position)) =
            (self.quit_card_layout(), self.window.pointer_position)
        {
            if state == ElementState::Pressed && button == MouseButton::Left {
                let target = restore::quit_hit(&layout, position.x, position.y);
                if let Some(answer) = restore::quit_answer(target) {
                    self.answer_quit_card(answer)?;
                }
            }
            return Ok(());
        }
        // The gate next, and it is the strictest modal the *window* has: every
        // press is swallowed, including the ones that land on its own scrim,
        // because the action it is standing in front of is already under way.
        if let (Some(layout), Some(position)) =
            (self.dirty_gate_layout(), self.window.pointer_position)
        {
            if state == ElementState::Pressed && button == MouseButton::Left {
                let target = restore::gate_hit(&layout, position.x, position.y);
                if let Some(answer) = restore::gate_answer(target) {
                    self.answer_dirty_gate(answer)?;
                }
            }
            return Ok(());
        }
        // The first-run card, in the order it is drawn. Every press is
        // swallowed, its own scrim included; a press on the face answers
        // nothing, and a press on a switch is not an answer to the card, only to
        // that row.
        if let (Some(layout), Some(position)) =
            (self.first_run_layout(), self.window.pointer_position)
        {
            if state == ElementState::Pressed && button == MouseButton::Left {
                let target = first_run::hit(&layout, position.x, position.y);
                self.answer_first_run(target)?;
            }
            return Ok(());
        }
        // The multi-line paste card, in the order it is drawn. Every press is swallowed, its own
        // scrim included; a press on the face answers nothing (0.4.4 ticket 02).
        if let (Some(layout), Some(position)) =
            (self.paste_card_layout(), self.window.pointer_position)
        {
            if state == ElementState::Pressed && button == MouseButton::Left {
                let target = restore::paste_card_hit(&layout, position.x, position.y);
                self.press_paste_card(target)?;
            }
            return Ok(());
        }
        // The update card, in the order it is drawn (0.4.6 U-19). Every press is swallowed, beside
        // the card as well as on it; a press on its face answers nothing and the `×` is Later.
        if let (Some(layout), Some(position)) =
            (self.update_card_layout(), self.window.pointer_position)
        {
            if state == ElementState::Pressed && button == MouseButton::Left {
                let target = restore::update_card_hit(&layout, position.x, position.y);
                self.press_update_card(target)?;
            }
            return Ok(());
        }
        // The uninstaller's confirmation card (T-UNINSTALL-UX), then the copy-back card (0.4.10
        // plan row 68d), in the order they are drawn: the first one up takes the press. Every
        // press is swallowed, beside the card as well as on it; the `×` is Cancel, or Not now.
        if let (Some(card), Some(position)) = (self.confirm_card_up(), self.window.pointer_position)
        {
            if state == ElementState::Pressed && button == MouseButton::Left {
                self.press_confirm_card(card, position.x, position.y)?;
            }
            return Ok(());
        }
        // **A notice takes its own presses** (user ruling, 2026-08-16), and it
        // takes them **before the modal family** (§7.1.6c-6b, 2026-08-18).
        //
        // The 2026-08-16 ordering put the cards after the modal on one premise —
        // "the two surfaces that are painted over it are surfaces that cannot be
        // open while it is" — and slice 5b makes that premise false: deleting a
        // profile is a verb *of* the settings dialog, and the card it raises
        // carries the only way back. A card painted over the scrim, showing a
        // verb, that answers no press would be worse than the thing the modal
        // rule was protecting: the scrim exists so that nothing *behind* it
        // answers, and a card is not behind it.
        //
        // Nothing else moves. The scrim still swallows every press that lands on
        // it, the caption run included; what changed is that a surface drawn
        // above the scrim is now hit-tested above it too, which is the two
        // saying one thing rather than two.
        if let Some(position) = self.window.pointer_position
            && state == ElementState::Pressed
            && self.press_toast(position)?
        {
            return Ok(());
        }
        // A modal means MODAL. Ahead of the chrome router, so the caption run —
        // the gear included — is behind the scrim like everything else, and no
        // press reaches a divider, a seat, the terminal's selection or a peek.
        if let (Some(layout), Some(position)) =
            (self.settings_layout(), self.window.pointer_position)
        {
            return self.settings_mouse_input(&layout, state, button, position);
        }
        // **The restore card, in the order it is drawn: every press is swallowed** (owner's
        // ruling 2026-09-25, 0.4.5 ticket 57 — the card is a full-window gate, as the paste card
        // is). A left press on one of its two buttons answers; a press anywhere else, on the card's
        // face or on the window beside it, reaches nothing — no pane takes the focus, no link
        // opens, no tab is switched, no program under it hears the button.
        if let (Some(layout), Some(position)) =
            (self.restore_layout(), self.window.pointer_position)
        {
            if state == ElementState::Pressed
                && button == MouseButton::Left
                && let Some(answer) =
                    restore::hit(&layout, position.x, position.y).and_then(restore::answer)
            {
                self.answer_restore_prompt(answer)?;
            }
            return Ok(());
        }
        // The git context menu, on the file menu's own level and answered by the
        // same three rules — a row runs it, a press outside puts it away and
        // then goes on being the press it was, which is how a second right press
        // moves it from one row to another.
        if let (Some(layout), Some(position)) =
            (self.git_menu_layout(), self.window.pointer_position)
        {
            match profiles::git_menu_hit(&layout, position.x, position.y) {
                Some(row) => {
                    if state == ElementState::Pressed && button == MouseButton::Left {
                        match row {
                            Some(row) => self.run_git_menu_row(row)?,
                            // A press in the prompt's field puts the caret at the seam under
                            // it, and a drag from there selects (0.4.9 plan row 180).
                            None if layout
                                .prompt_rects()
                                .is_some_and(|rects| rects.field_holds(position.x, position.y)) =>
                            {
                                self.press_field(
                                    crate::runtime::pointer::FieldDrag::GitPrompt,
                                    position,
                                )?;
                            }
                            None => {}
                        }
                    }
                    return Ok(());
                }
                None => {
                    if state == ElementState::Pressed {
                        self.close_git_menu()?;
                    }
                }
            }
        }
        // The terminal's own menu, on the git menu's level and by its three
        // rules — a row runs it, its padding swallows, and a press outside puts
        // it away and then goes on being the press it was, which is how a second
        // right press moves it from one pane to another.
        if let (Some(layout), Some(position)) =
            (self.term_menu_layout(), self.window.pointer_position)
        {
            match profiles::term_menu_hit(&layout, position.x, position.y) {
                Some(hit) => {
                    if state == ElementState::Pressed && button == MouseButton::Left {
                        // The `Split with` heading is the one entry whose press
                        // is not a verb: it opens the child list, which is the
                        // `→` key's job through the same door.
                        if matches!(hit, profiles::TermMenuHit::Row(entry) if entry.has_submenu()) {
                            let open = self
                                .window
                                .term_menu
                                .as_ref()
                                .is_some_and(|menu| menu.submenu_open);
                            self.set_term_submenu(!open)?;
                        } else {
                            self.run_term_menu_row(hit)?;
                        }
                    }
                    return Ok(());
                }
                None => {
                    if state == ElementState::Pressed {
                        self.close_term_menu()?;
                    }
                }
            }
        }
        // The file menu, above the float and above the other two popups, for the
        // reason `refresh_overlay` gives: it is drawn over the floating window
        // because it is very often *about a row inside it*, and a press has to
        // reach whatever is drawn on top.
        if let (Some(layout), Some(position)) =
            (self.file_menu_layout(), self.window.pointer_position)
        {
            match profiles::file_menu_hit(&layout, position.x, position.y) {
                Some(row) => {
                    if state == ElementState::Pressed
                        && button == MouseButton::Left
                        && let Some(row) = row
                    {
                        self.run_file_menu_row(row)?;
                    }
                    return Ok(());
                }
                None => {
                    // A press outside puts it away and then goes on being the
                    // press it always was — including a *second right press*,
                    // which is how a context menu is moved from one row to
                    // another everywhere else, and which the raise below then
                    // completes.
                    //
                    // **Unless it landed on the control that raised it**
                    // (owner's report 2026-09-13), in which case putting it away
                    // is the whole of what the press does. This is the menu the
                    // preview rail's `Open ⌄` pill and its breadcrumb's `…` chip
                    // both raise, and until the rule was written neither could be
                    // shut by pressing it again: the arm closed the menu and the
                    // same press went on to the button, which opened it back up.
                    // See [`Self::press_on_its_own_trigger`].
                    if state == ElementState::Pressed {
                        let own = self.press_on_its_own_trigger(Popup::File, position);
                        if own.dismisses() {
                            self.close_file_menu()?;
                        }
                        if own.ends_the_press() {
                            return Ok(());
                        }
                    }
                }
            }
        }
        // The pane head's menu, on the file menu's level and by its three rules:
        // a row runs on a left press, the menu's own padding swallows, and a
        // press outside puts it away and then goes on being the press it always
        // was — including a second right press, which is how a context menu is
        // moved from one head to another.
        //
        // **Except the `⌄` itself**, which is not "outside": a press there is
        // this menu's close and is spent being it — the one rule every triggered
        // popover in this window is under since 2026-09-13. It used to be spelled
        // here as "leave the press alone and let the button toggle for itself",
        // which said the same thing about this menu only, and said nothing at all
        // about the two menus that had no toggle to fall back on.
        if let (Some(layout), Some(position)) =
            (self.pane_menu_layout(), self.window.pointer_position)
        {
            match profiles::pane_menu_hit(&layout, position.x, position.y) {
                Some(hit) => {
                    if state == ElementState::Pressed && button == MouseButton::Left {
                        // The submenu heading is the one entry whose press is not
                        // a verb: it opens the child menu, which is the `→` key's
                        // job through the same door.
                        if let profiles::PaneMenuHit::Row(row) = hit
                            && row.has_submenu()
                        {
                            // **A press on a heading toggles that heading's own
                            // list** (B9), which is the same sentence it always
                            // made and no longer the same as "toggle the child":
                            // pressing `Move to window` while `Split with` is
                            // open opens the one you pressed rather than closing
                            // the one you did not.
                            let open = self.window.pane_menu.as_ref().and_then(|menu| menu.submenu);
                            self.set_pane_submenu((open != Some(row)).then_some(row))?;
                        } else {
                            self.run_pane_menu_row(hit)?;
                        }
                    }
                    return Ok(());
                }
                None => {
                    if state == ElementState::Pressed {
                        // **A right press on the menu's own head is a click on
                        // its button too** (owner follow-up 2026-09-23): the
                        // head's whole bar raises this menu on a right press,
                        // so a second right press there pins a peek and
                        // closes a pinned menu, exactly as the `⌄` does.
                        let own = if button == MouseButton::Right
                            && a_right_press_is_on_the_pane_menus_head(
                                self.window.pane_menu.as_ref().map(|menu| menu.seat),
                                self.chrome_target_at(position),
                            ) {
                            press_pins_a_peek(OwnPress::Spent, self.chevron_menu_up(Popup::Pane))
                        } else {
                            self.press_on_its_own_trigger(Popup::Pane, position)
                        };
                        if own.dismisses() {
                            self.window.chevrons.clear();
                            self.close_pane_menu()?;
                        }
                        if own.ends_the_press() {
                            return Ok(());
                        }
                    }
                }
            }
        }
        // A tab's own menu (丙2), by the pane menu's three rules with none of
        // its exceptions: a row runs on a left press, the menu's own padding
        // swallows, and a press outside puts it away and then goes on being the
        // press it always was — including a second right press, which is how a
        // context menu is moved from one tab to another.
        //
        // There is no opener to spare here the way the pane menu spares its `⌄`:
        // this menu has no button, only a gesture, so every press that misses it
        // really is outside.
        if let (Some(layout), Some(position)) =
            (self.tab_menu_layout(), self.window.pointer_position)
        {
            match profiles::tab_menu_hit(&layout, position.x, position.y) {
                Some(hit) => {
                    if state == ElementState::Pressed && button == MouseButton::Left {
                        // The submenu heading is the one entry whose press is not
                        // a verb: it opens the window list, which is the `→`
                        // key's job through the same door.
                        if matches!(hit, profiles::TabMenuHit::Row(row) if row.has_submenu()) {
                            let open = self
                                .window
                                .tab_menu
                                .as_ref()
                                .is_some_and(|menu| menu.submenu_open);
                            self.set_tab_submenu(!open)?;
                        } else {
                            self.run_tab_menu_row(hit)?;
                        }
                    }
                    return Ok(());
                }
                None => {
                    if state == ElementState::Pressed {
                        self.close_tab_menu()?;
                    }
                }
            }
        }
        // **The palette** (DESIGN.md §7.55), by the same three rules a fifth
        // time: a row runs on a left press, the box's own padding swallows, and
        // a press outside puts it away and then goes on being the press it
        // always was. The mock-up's `pointerdown` handler outside `.palette` is
        // exactly this third rule, and its `click` on a row is the first.
        //
        // The layout is the one the last frame drew rather than one measured
        // here, because this router is `&self` — [`WindowRuntime::palette_layout`].
        if let (Some(layout), Some(position)) = (
            self.window.palette_layout.clone(),
            self.window.pointer_position,
        ) {
            match palette::hit(&layout, position.x, position.y) {
                Some(Some(index)) => {
                    if state == ElementState::Pressed && button == MouseButton::Left {
                        if let Some(palette) = self.window.palette.as_mut() {
                            palette.point_at(index);
                        }
                        self.run_palette_row()?;
                    }
                    return Ok(());
                }
                Some(None) => {
                    if state == ElementState::Pressed {
                        // A press in the input puts the caret at the seam under it, and a drag
                        // from there selects (0.4.9 plan row 180); the rest of the box swallows.
                        if layout.field_holds(position.x, position.y) {
                            self.press_field_by(
                                crate::runtime::pointer::FieldDrag::Palette,
                                button,
                                position,
                            )?;
                        }
                        return Ok(());
                    }
                }
                None => {
                    if state == ElementState::Pressed {
                        self.close_command_palette()?;
                    }
                }
            }
        }
        // The graph's branch filter, by the same three rules, with one change:
        // a row does *not* put it away. It is a list of settings and picking two
        // branches means picking one and then the other — see
        // `run_graph_filter_row`.
        if let (Some(layout), Some(position)) = (
            self.graph_filter_menu_layout(),
            self.window.pointer_position,
        ) {
            match profiles::git_filter_menu_hit(&layout, position.x, position.y) {
                Some(row) => {
                    if state == ElementState::Pressed
                        && button == MouseButton::Left
                        && let Some(row) = row
                    {
                        self.run_graph_filter_row(&row)?;
                    }
                    return Ok(());
                }
                None => {
                    // **A press on the button that opened it is not an outside
                    // press** (user report, 2026-08-19). Without it the second
                    // press was two acts in one turn of the loop: this line put
                    // the menu away, and the same press then reached the toolbar
                    // and found no menu open to toggle — so `All branches`
                    // re-opened under the pointer every time it was pressed and
                    // could not be shut by pressing it again.
                    //
                    // The 2026-08-19 fix spared the press instead of spending it,
                    // and named the button by [`seats::ChromeTarget`] — which a
                    // graph drawn in a torn-off window has none of, so the report
                    // stayed true there for another three weeks. The rule is the
                    // window's now and names the tool on either host.
                    if state == ElementState::Pressed {
                        let own = self.press_on_its_own_trigger(Popup::GraphFilter, position);
                        if own.dismisses() {
                            self.close_graph_filter_menu()?;
                        }
                        if own.ends_the_press() {
                            return Ok(());
                        }
                    }
                }
            }
        }
        // A recording's speed list (row 23), by the same three rules and the file
        // menu's fourth: a row runs on a left press and puts the list away. Its
        // arm is written where pointer data is read ([`Self::press_video_rate_menu`]).
        if self.press_video_rate_menu(state, button)? {
            return Ok(());
        }
        // **The glance card takes its own presses** (user ruling, 2026-08-14),
        // above the float and below the menus — the order it is drawn in.
        //
        // A release is handed on rather than claimed: letting go of a thumb ends
        // the drag, and the same release still has to reach whatever else was
        // waiting for one.
        // Its releases are its capture's (`Self::release_capture`).
        if state == ElementState::Pressed && self.press_file_peek(button)? {
            return Ok(());
        }
        // **The right press that raises a tab's own menu** (丙2, the gesture
        // audit of 2026-08-26).
        //
        // First of the right-press openers, because the tab list is the first
        // thing `chrome_target_at` asks and for that hit test's own reason
        // (Q179): an open icon rail lies *over* the panes, so a right press on a
        // rail row is over a files column as often as not, and an opener that
        // let the column answer first would raise a file row's menu on a press
        // that landed on a tab.
        //
        // **The target reaches here from all three tab surfaces** — the
        // horizontal strip, the vertical rail and focus mode's column of cards —
        // because all three answer `ChromeTarget::Tab(index)` through the one
        // `chrome_target_at`, which is what makes "right-clicking a tab" one
        // sentence rather than three handlers.
        //
        // **And it moves nothing.** The chrome router below answers only the
        // left button, so this press neither focuses nor activates the tab: the
        // menu's subject is the tab that was pointed at, whichever tab is in
        // front.
        if state == ElementState::Pressed
            && button == MouseButton::Right
            && let Some(position) = self.window.pointer_position
            && let Some(seats::ChromeTarget::Tab(index)) = self.chrome_target_at(position)
            && let Some(tab) = self.window.tabs.get(index).map(|tab| tab.id)
        {
            self.open_tab_menu_at(tab, position)?;
            return Ok(());
        }
        // The right press that raises it (K143/K146). Both hosts, float first
        // because the float is drawn over the columns.
        if state == ElementState::Pressed
            && button == MouseButton::Right
            && let Some(position) = self.window.pointer_position
            && let Some(target) = self.file_row_under(position)
        {
            self.open_file_menu(target, [position.x as f32, position.y as f32])?;
            return Ok(());
        }
        // The right press that raises the pane head's menu (user ruling,
        // 2026-08-15). Below the file rows because a files column's head sits
        // over its own rows and the rows are the more specific thing; above the
        // chrome router below because that router answers only the left button
        // and would otherwise let this press fall all the way through to the
        // shell's own mouse protocol.
        //
        // Every part of the head, its buttons included. A right click on the `×`
        // is not a request to close — the head's whole bar is one context, and
        // an 18-pixel hole in it that silently means something else is exactly
        // the kind of edge a hand finds by accident.
        if state == ElementState::Pressed
            && button == MouseButton::Right
            && let Some(position) = self.window.pointer_position
            && let Some(
                seats::ChromeTarget::PaneHeader(seat)
                | seats::ChromeTarget::PaneClose(seat)
                | seats::ChromeTarget::PaneFiles(seat)
                | seats::ChromeTarget::PaneMenu(seat),
            ) = self.chrome_target_at(position)
        {
            self.open_pane_menu(seat, [position.x as f32, position.y as f32])?;
            // **A right click is a click** (owner follow-up 2026-09-23): the
            // menu it raises is pinned, and never closes on leave.
            self.pin_the_chevron_menu_a_press_opened(Popup::Pane);
            return Ok(());
        }
        // The right press that raises a repository row's own menu (v2 ④). Below
        // the two above it because both of those are more specific surfaces
        // standing over the same panes, and above the chrome router below for
        // the pane head's reason: that router answers only the left button and
        // would let this press fall all the way through to the shell.
        //
        // A press on a row with no verbs — a heading, a detail block, the
        // working tree with nothing to compare against — raises nothing and is
        // *not* consumed, so it goes on meaning what it meant before.
        if state == ElementState::Pressed
            && button == MouseButton::Right
            && let Some(position) = self.window.pointer_position
            && self.open_git_menu_at(position)?
        {
            return Ok(());
        }
        // A peek header press that never travelled stops waiting here, and means
        // nothing — rule ① of the 2026-08-12 ruling. It is cleared rather than
        // answered, and the release is deliberately *not* consumed: "pressed and
        // let go without moving" is the absence of a gesture, so whatever that
        // release meant before this feature existed it still means.
        //
        // Ahead of the arming below rather than after it, so the press that arms
        // one is not the event that throws it away.
        self.drop_float_head_press();
        // **A float carrying a page has no body of its own to press** (§7.14a).
        // Its head, its grip and its `DOCK` still answer for themselves — those
        // are the window — but the rectangle between them *is* the page, exactly
        // as a docked pane's body is, and a chassis that took the press there
        // would be answering for a document that is not in it.
        //
        // Above `press_float` and nowhere else. A **docked** page that a
        // floating window happens to cover is still covered by it, and the float
        // rightly wins there; what is claimed here is only the page the float is
        // itself carrying.
        if let Some(position) = self.window.pointer_position
            && let Some(leaf) = self.web_page_at(position)
            && self.float_holding_the_page(leaf).is_some()
        {
            self.press_web_page(state, button, position)?;
            return Ok(());
        }
        // The float takes the press where it is drawn, above the layout and below
        // the modals. It is not in the menus' mutually exclusive chain — a menu is
        // dismissed by a press outside it and this deliberately is not (§7.1.2:
        // click-away does not close a pinned window; you click into the terminal
        // to work beside it) — so a press that misses it simply goes on being the
        // press it always was.
        if state == ElementState::Pressed
            && button == MouseButton::Left
            && let Some(position) = self.window.pointer_position
            && self.press_float(position)?
        {
            return Ok(());
        }
        // The picker takes the press only where it is drawn. A press on a row
        // starts that profile's tab; a press on the menu's own padding is the
        // menu's and does nothing; a press anywhere else puts it away and then
        // goes on to be the press it always was.
        if let (Some(layout), Some(position)) =
            (self.profile_menu_layout(), self.window.pointer_position)
        {
            match profiles::hit(
                &layout,
                &self.app.profile_programs,
                self.app.recent.entries(),
                position.x,
                position.y,
            ) {
                Some(row) => {
                    if state == ElementState::Pressed && button == MouseButton::Left {
                        self.close_profile_menu()?;
                        // The row says which door it is. An untagged index here
                        // would have started PowerShell every time somebody
                        // clicked a Recent entry — the same row number means two
                        // different things in two different sections.
                        match row {
                            Some(profiles::MenuRow::Profile(index)) => {
                                // The row's id, taken on the frame the row was
                                // drawn from: the press is the last moment this
                                // position is certainly that profile.
                                self.new_tab_with_profile(&profiles::id(index), None)?;
                            }
                            Some(profiles::MenuRow::Recent(index)) => {
                                self.reopen_recent(index)?;
                            }
                            // The mouse door onto the files column. Every row
                            // above makes a tab; this one gives the tab you are
                            // in a pane, through the same verb `Ctrl+Shift+B`
                            // reaches.
                            Some(profiles::MenuRow::FilesPane) => {
                                self.toggle_files_pane()?;
                            }
                            // The picker's own `close_profile_menu` above is
                            // what §7.1.6e asks for here: the menu is already
                            // shut before a system modal goes up over it.
                            Some(profiles::MenuRow::NewInFolder) => {
                                self.browse_for_new_tab_root();
                            }
                            None => {}
                        }
                    }
                    return Ok(());
                }
                None => {
                    if state == ElementState::Pressed {
                        let own = self.press_on_its_own_trigger(Popup::Profile, position);
                        if own.dismisses() {
                            self.close_profile_menu()?;
                        }
                        if own.ends_the_press() {
                            return Ok(());
                        }
                    }
                }
            }
        }
        // The root menu, on exactly the terms the picker above takes its press.
        if let (Some(layout), Some(position)) =
            (self.root_menu_layout(), self.window.pointer_position)
        {
            let choices = self
                .window
                .root_menu
                .seat()
                .map(|seat| self.root_choices(seat))
                .unwrap_or_default();
            match profiles::root_menu_hit(&layout, position.x, position.y) {
                Some(row) => {
                    if state == ElementState::Pressed && button == MouseButton::Left {
                        let seat = self.window.root_menu.seat();
                        // **The pin does not close the menu** (user ruling
                        // 2026-08-19). Every other press here is an answer and
                        // an answer puts the question away; a pin is a change to
                        // the list you are looking at, and the row you just
                        // kept has to be seen arriving at the top of it.
                        match (seat, row) {
                            (
                                _,
                                Some(profiles::RootMenuHit::Pin(profiles::RootMenuRow::Choice(
                                    index,
                                ))),
                            ) => {
                                if let Some(choice) = choices.get(index) {
                                    let path = choice.path.clone();
                                    self.toggle_folder_pin(&path)?;
                                }
                            }
                            (
                                Some(seat),
                                Some(profiles::RootMenuHit::Row(profiles::RootMenuRow::Choice(
                                    index,
                                ))),
                            ) => {
                                self.close_root_menu()?;
                                if let Some(choice) = choices.get(index) {
                                    let path = choice.path.clone();
                                    self.reroot_files_column(seat, &path)?;
                                }
                            }
                            (
                                Some(seat),
                                Some(profiles::RootMenuHit::Row(profiles::RootMenuRow::Browse)),
                            ) => {
                                self.close_root_menu()?;
                                self.browse_for_root(seat);
                            }
                            _ => {
                                self.close_root_menu()?;
                            }
                        }
                    }
                    return Ok(());
                }
                None => {
                    // A press outside puts it away and then goes on to be the
                    // press it always was — except on the button that opened it,
                    // where putting it away is all the press does and it would
                    // otherwise be shut here and re-opened one line later.
                    if state == ElementState::Pressed {
                        let own = self.press_on_its_own_trigger(Popup::Root, position);
                        if own.dismisses() {
                            self.close_root_menu()?;
                        }
                        if own.ends_the_press() {
                            return Ok(());
                        }
                    }
                }
            }
        }
        // The preview's switcher, on exactly the terms the two menus above take
        // their press. Its "except the button that opened it" is the name (P136),
        // which would otherwise be shut here and re-opened one line later — and
        // which is also half of a double click, so the press is spent on the
        // close and the chain the name keeps is left alone.
        if let Some(seat) = self.preview_menu_seat()
            && let (Some(layout), Some(position)) =
                (self.preview_menu_layout(), self.window.pointer_position)
        {
            let items = self.preview_menu_items(seat);
            match profiles::preview_menu_hit(&layout, &items, position.x, position.y) {
                Some(row) => {
                    if state == ElementState::Pressed && button == MouseButton::Left {
                        match row {
                            // The root menu's rule, one menu over: a pin changes
                            // the list you are looking at and leaves it up.
                            Some(profiles::PreviewMenuHit::Pin(index)) => {
                                if let Some(keep) =
                                    items.get(index).and_then(|item| item.keep.clone())
                                {
                                    self.toggle_switcher_pin(seat, &keep)?;
                                }
                            }
                            Some(profiles::PreviewMenuHit::Row(index)) => {
                                self.choose_preview_row(seat, index)?;
                            }
                            // The browser profile section (0.5.0 T-05-BROWSER-PROFILES): the row
                            // puts its list out and leaves the menu up, as the pin does; an item
                            // of the list is chosen and shuts it.
                            Some(profiles::PreviewMenuHit::Profiles) => {
                                self.toggle_preview_profiles()?;
                            }
                            Some(profiles::PreviewMenuHit::Profile(index)) => {
                                self.choose_preview_profile(seat, index)?;
                            }
                            None => {
                                self.close_preview_menu()?;
                            }
                        }
                    }
                    return Ok(());
                }
                None => {
                    if state == ElementState::Pressed {
                        let own = self.press_on_its_own_trigger(Popup::Preview, position);
                        if own.dismisses() {
                            self.close_preview_menu()?;
                        }
                        if own.ends_the_press() {
                            return Ok(());
                        }
                    }
                }
            }
        }
        // **A surface inside a pane owns every press on the points it claims**
        // (T-STRIP-HOVER-THROUGH and the owner's ruling of 2026-10-04) — the
        // search capsule, then a notice strip, in the order
        // `IN_PANE_SURFACES_TOP_FIRST` states for the paint and for
        // `pointer_target_at` at once. Below every popup and floating window,
        // which have all answered above, and above everything in the pane — the
        // hosted page, the chrome router, the rendered page's context menu, the
        // shell's own mouse protocol — so no reader below sees a press the glass
        // shows landing on one of these two.
        //
        // The left button is the surface's own verb; **any other button is
        // swallowed** rather than handed to what the surface covers, the same
        // answer a toast's body gives: a right click on the strip is not a right
        // click on the document under it. A release is not claimed — a gesture
        // that began elsewhere ends wherever the hand lets go.
        //
        // *"The capsule is one control: any press hands the caret back"* (B74),
        // which is why even a press on its bare padding is claimed. The pane
        // underneath has already taken the layout focus: D40 runs above this and
        // consumes nothing.
        if state == ElementState::Pressed
            && let Some(position) = self.window.pointer_position
            && self.press_in_pane_surface(button, position)?
        {
            return Ok(());
        }
        // **A press inside a hosted page is the page's** (web preview slice 1).
        //
        // Below every surface that floats over the window — each of those has
        // already returned above — and above the chrome router, because inside
        // that rectangle there is no chrome to route to: the page is what the
        // pane's body *is*.
        if let Some(position) = self.window.pointer_position
            && self.point_is_on_the_web_page(position)
        {
            self.press_web_page(state, button, position)?;
            return Ok(());
        }
        // **A button coming up is heard even after the pointer has left this
        // window**, and a button going down is not — the whole of that rule is
        // [`button_router_position`], which is where its reasons are written. A
        // hover is not given the grace either, for the same reason a press is
        // not: it asks where the hand *is*.
        let router_position = button_router_position(
            state,
            self.window.pointer_position,
            self.window.pointer_last_seen,
        );
        // **A middle press on a file row is the start of "open beside"** (owner's
        // ruling 2026-10-23, row 45), on a column's tree or a floating one. Asked
        // here, below every popup, the floating windows' own presses and the
        // surfaces inside a pane, and above the chrome router, whose middle
        // button answers only a tab. Its release is the slot's, so only the
        // press is answered on this road.
        if self.press_files_row_middle(state, button)? {
            return Ok(());
        }
        if let Some(position) = router_position
            && self.chrome_mouse_input(state, button, position)?
        {
            return Ok(());
        }
        // **The download sheet takes every press inside it** (§7.7 ④), above
        // the capsule and the strip in the order it is drawn. The verb answers;
        // the scrim and the card swallow. **A press on the scrim is not a
        // dismissal**: the one thing a reader must not be able to lose by
        // accident is the only notice saying a file they asked for did not
        // arrive, so Escape is the way out and it is the only one.
        if state == ElementState::Pressed
            && let Some(position) = self.window.pointer_position
            && self.press_web_sheet(position)?
        {
            return Ok(());
        }
        // **The rail takes its own press** — above the pane's cells, below every
        // surface that floats over the window, which is the order it is drawn in.
        //
        // The mock-up binds this in the *capture* phase specifically "to beat the
        // pane click handler wired per-pane" (8488-8503); here that is simply
        // where the arm stands. A press on the band is a jump and never a
        // selection: a column of ticks that also began a drag would turn the tick
        // you missed into a selection nobody asked for.
        //
        // The pane it is on has already taken the layout focus — D40 runs above
        // this router and consumes nothing, so a press on a rail is a press
        // inside a pane like any other. That is the right way round: the rail is
        // *part of* the pane's own edge, not a control floating over it, and a
        // window where clicking a pane focused it except on one nine-pixel strip
        // would have an edge nobody finds on purpose.
        if state == ElementState::Pressed
            && button == MouseButton::Left
            && let Some(position) = self.window.pointer_position
            && self.press_command_rail(position)?
        {
            return Ok(());
        }
        if state == ElementState::Pressed
            && let Some((math_seat, math_hit)) = self.math_hit()
            && matches!(button, MouseButton::Left | MouseButton::Right)
        {
            let Some(target) = self.paste_target(math_seat) else {
                return Ok(());
            };
            // Formula pixels are one indivisible presentation object in this slice. Swallowing the
            // complete press/release pair intentionally prevents half-source selections and keeps
            // both local selection and application mouse reporting from seeing synthetic cells.
            self.latch_mouse_route(MouseRoute::MathBlock, button);
            // **A mark that is being held says so** (owner's ruling 2026-09-14
            // ②), and it says so before the verb runs: toggling the source
            // republishes this pane's frame from inside the arm below, and a
            // press ink written afterwards would miss that very frame.
            if button == MouseButton::Left {
                self.window.math_tool_pressed = match math_hit.target {
                    MathHitTarget::ToggleSource => Some((
                        math_hit.anchor.clone(),
                        formula_tools::FormulaTool::ToggleSource,
                    )),
                    MathHitTarget::CopyLatex => Some((
                        math_hit.anchor.clone(),
                        formula_tools::FormulaTool::CopyLatex,
                    )),
                    MathHitTarget::Block | MathHitTarget::Failure => None,
                };
            }
            match (button, math_hit.target) {
                (MouseButton::Left, MathHitTarget::ToggleSource) => {
                    // **And it travels rather than jumping** (owner's ruling
                    // 2026-09-15, §7.1.5p ⑪). The one-frame switch this used to
                    // be still happens — under `Motion::Reduced`, on the live
                    // plane, and wherever the two faces cannot be measured — and
                    // it happens inside this door rather than beside it.
                    self.press_math_toggle(target, &math_hit.anchor)?;
                }
                (MouseButton::Left, MathHitTarget::CopyLatex) => {
                    self.copy_math_latex(target, &math_hit.anchor)?;
                    // The press's own frame: nothing else in this gesture asks
                    // for one. The tick itself reaches the glass on the turn the
                    // copy lands (`ClipboardWriteEffect::MathCopied`).
                    self.repaint_hovered_pane()?;
                }
                (MouseButton::Right, _) => match self
                    .window
                    .math_context_menu
                    .request(crate::i18n::Text::FormulaMenuCopyLatex.text())
                {
                    Ok(true) => {
                        self.window.pending_math_context_anchor =
                            Some((target, math_hit.anchor.clone()));
                    }
                    Ok(false) => {}
                    Err(error) => {
                        crate::diagnostics::stderr_line(format!(
                            "recoverable formula context-menu queue failure: {error}"
                        ));
                    }
                },
                (MouseButton::Left, MathHitTarget::Block) => {
                    if self.shell().terminal_model().view_selection().is_some() {
                        self.clear_selection();
                        self.publish_interaction_frame()?;
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        // **A rendered page's own context menu** (user report 2026-08-28),
        // asked before the cell lookup below because a preview seat has no cells
        // and the lookup is where a press on one dies.
        //
        // It is the *terminal's* menu with a page's row list in it
        // ([`profiles::TermMenuPane`]): a right click inside a pane is one
        // gesture, and a second menu machine for two verbs would be a second
        // place for this house's own menu behaviour to drift.
        if state == ElementState::Pressed
            && button == MouseButton::Right
            && let Some(position) = self.window.pointer_position
            && let Some(seat) = seats::pane_at(&self.seat_layout, position.x, position.y)
            && self
                .preview_rendered_surface_at(position)
                .is_some_and(|surface| surface == self.preview_here(seat))
        {
            return self.open_page_menu_at(seat, position);
        }
        let Some((hit_seat, hit)) = self.pane_frame_hit() else {
            // No cell under the pointer at all — the router is out of surfaces
            // and the event ends here (`BT_MOUSE_TRACE`).
            self.mouse_trace(|| "pane_press seat=none".to_owned());
            return Ok(());
        };
        // **The terminal's own context menu** (ticket #62), above the forwarding
        // below it and below every surface that can stand over a pane — which is
        // every arm before this one.
        //
        // The modes are read off **the pane the press landed in** and not off
        // `self.session`, which is the focused leaf: a right press does not move
        // the focus (`chrome_mouse_input` answers only the left button), so
        // asking the keyboard's pane whether *this* pane's program is tracking
        // the mouse would answer a question about the wrong shell — a `vim` in
        // the pane next door would take the menu away from a PowerShell, or fail
        // to keep it away from itself.
        if state == ElementState::Pressed
            && button == MouseButton::Right
            && let Some(position) = self.window.pointer_position
            && let Some(modes) = self
                .sessions
                .get(&hit_seat)
                .map(|TerminalPane { session: leaf, .. }| leaf.terminal_model().terminal_modes())
            && right_press_raises_terminal_menu(modes, self.window.modifiers)
        {
            return self.open_term_menu_at(hit_seat, position);
        }
        let Some(protocol_button) = protocol_mouse_button(button) else {
            return Ok(());
        };
        // Mouse-protocol forwarding is a shell's mode, so a tab with no shell
        // forwards nothing (§7.1.6h) — the same `return` a pane with no
        // forwardable hit already takes one line down.
        let Some(modes) = self
            .focused()
            .map(|leaf| leaf.terminal_model().terminal_modes())
        else {
            return Ok(());
        };
        let Some(forwarded_hit) = self.forwarded_mouse_hit() else {
            return Ok(());
        };
        // Asked of the *pressed* cell rather than the forwarded one: the two are
        // the same cell seen through two maps — `hit` is where the pointer is in
        // this pane's own presented frame, which is the frame the underline was
        // painted on and the frame the scan named its references in, while
        // `forwarded_hit` has already been folded onto the live grid for the
        // child's benefit. The mark and the verb must be read off the same map or
        // a press one row from the underline could claim it.
        let target = self.pressed_cell_target(hit);
        // **The fork the second half of the report turns on** (`BT_MOUSE_TRACE`).
        //
        // Claude Code prints its links with 1000/1002/1003/1006 on, so a press in
        // one of its panes belongs to the child *unless* the cell carries a
        // target this window verified — and a link the application broke across
        // three printed rows is exactly a link the cell scan may fail to name.
        // When that happens the press is forwarded and nothing opens, which is
        // the same nothing every other suspect produces. The cell's own answer
        // and the pressed-cell verdict are both written here so the two can be
        // told apart.
        self.mouse_trace(|| {
            format!(
                "pane_press seat={hit_seat:?} cell={},{} forwarded_cell={},{} pressed_target={target:?} link={:?} image={:?}",
                hit.row,
                hit.column,
                forwarded_hit.row,
                forwarded_hit.column,
                self.hyperlink_hit(hit),
                self.local_image_path_hit(hit),
            )
        });
        // The shell the press is handed to — the focused one, which D40 made
        // the pressed pane on the way down — recorded on the route as its owner.
        let Some(owner) = self.paste_target(self.focused_leaf) else {
            return Ok(());
        };
        // The route this press may latch, or the release may end, in the slot.
        let mut route = self.held_mouse_route().cloned();
        let answered = route_forwarded_mouse_button(
            &mut route,
            state,
            protocol_button,
            forwarded_hit,
            modes,
            self.window.modifiers,
            target,
            owner,
        );
        if answered.is_some() {
            match route {
                Some(route) => {
                    self.latch_mouse_route(route, button);
                    // What the program was told, in case the gesture ends without its release.
                    self.note_the_last_report_sent(forwarded_hit, self.window.modifiers);
                }
                None => self.drop_mouse_route(),
            }
        }
        if let Some(bytes) = answered {
            self.mouse_trace(|| {
                format!(
                    "pane_press forwarded=1 bytes={} route={}",
                    bytes.len(),
                    self.mouse_route_name()
                )
            });
            // A press or a release forwarded into a program running there is as much a claim on it
            // as a keystroke (user ruling 2026-08-25). Read at this door and not inside
            // `send_user_input`, for that function's own stated reason.
            self.answer_attention(self.focused_leaf, UserInputKind::MouseButton);
            return self.send_user_input(
                &bytes,
                "forward mouse button event to PTY",
                UserInputKind::MouseButton,
            );
        }
        match state {
            ElementState::Pressed if button == MouseButton::Left => {
                // The selection is addressed to the shell in the pressed pane,
                // as the forwarded press is to the focused one.
                let Some(owner) = self.paste_target(hit_seat) else {
                    return Ok(());
                };
                self.begin_local_selection(owner, hit)
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn vertical_wheel_travel(&self, delta: MouseScrollDelta, page: f32) -> f32 {
        self.wheel_travel(delta, page, false)
    }

    /// How far one report moves a chrome scroller, in pixels, along the axis it
    /// is being spent on.
    ///
    /// **Positive travels back on both axes** — back up a document, back along a
    /// line toward its start — and the two agree without anything here having to
    /// arrange it. winit reports a wheel turned away from the hand as positive
    /// `y`; its Windows backend negates `WM_MOUSEHWHEEL`, whose own sign is
    /// positive for a tilt to the *right*, so a tilt left arrives as positive
    /// `x`. Both components therefore already mean "back", every caller
    /// subtracts whatever it is given from the offset it keeps, and the one place
    /// a sign could have been introduced is this comment.
    ///
    /// **A notch travels the same distance whichever way it is turned**, which is
    /// why the lines-per-notch multiplier is the same on both axes: a gesture
    /// that changed length depending on the direction of the hand is a distance
    /// the hand has to relearn. `page` is the screenful along *this* axis, so the
    /// "one screen at a time" wheel setting means one screen either way.
    pub(in crate::runtime) fn wheel_travel(
        &self,
        delta: MouseScrollDelta,
        page: f32,
        sideways: bool,
    ) -> f32 {
        match delta {
            MouseScrollDelta::LineDelta(x, y) => {
                let line = self.line_height_subpixels().get() as f32
                    / bt_viewport::SUBPIXELS_PER_PX as f32;
                let amount =
                    match recoverable_wheel_scroll_amount(bt_platform::wheel_scroll_amount()) {
                        bt_platform::WheelScrollAmount::Lines(lines) => lines as f32 * line,
                        // A page of a scroller is a screenful of it.
                        bt_platform::WheelScrollAmount::Page => page,
                    };
                if sideways { x * amount } else { y * amount }
            }
            MouseScrollDelta::PixelDelta(position) => {
                if sideways {
                    position.x as f32
                } else {
                    position.y as f32
                }
            }
        }
    }

    /// Take one notch, saying what turned it: the platform's wheel
    /// ([`WheelHand::Device`]) or a finger's pan ([`Self::spend_parked_pans`],
    /// [`WheelHand::Finger`], 0.4.9 plan row 117). See [`WheelBurst`] for why
    /// this is not [`Self::mouse_wheel`]. A report of another hand than the
    /// burst holds spends the burst first, as a report of the other currency
    /// does.
    pub(crate) fn queue_wheel(
        &mut self,
        reported: MouseScrollDelta,
        hand: WheelHand,
    ) -> Result<()> {
        self.window.wheel_events = self.window.wheel_events.saturating_add(1);
        // **The wheel road's own first station** (`BT_MOUSE_TRACE`, §7.60): the
        // *raw* report, as the driver sent it, before [`WheelBurst`] merges it
        // into whatever is already held. `mouse_wheel` prints the merged one, so
        // both currencies of the same gesture are in the file; the `events`
        // counter on both lines is what pairs a flush with the reports that fed
        // it, and `carried` is what was already held when this one arrived.
        //
        // It stays the platform's word and not this window's, which is what makes
        // the pair of stations worth having on a Mac: a `Shift` gesture there is
        // reported sideways and stood back up one line below
        // ([`upright_wheel`]), so `raw_delta=lines:3,0` at this station against
        // `flushed=lines:0,3` at the next *is* the rewrite, legible without a
        // debugger.
        let carried = self.window.wheel_burst;
        let events = self.window.wheel_events;
        self.mouse_trace(|| {
            format!(
                "wheel_queue raw_delta={} hand={} carried={} events={events}",
                mouse_trace::delta_word(reported),
                hand.word(),
                carried.map_or_else(
                    || "none".to_owned(),
                    |(burst, _)| mouse_trace::delta_word(burst.delta())
                ),
            )
        });
        // **The platform's report becomes this window's here**, and on exactly
        // one desktop that is a change of shape rather than a change of owner.
        // Above the merge, so a burst is accumulated in one currency and every
        // station past it — the math block's pan, the local subpixels, the column
        // arithmetic — reads a report that means what the hand meant.
        //
        // The desktop is asked of `host_platform()` and not of a `cfg!` here, for
        // [`upright_wheel`]'s stated reason and for `first_run`'s: this window
        // reads the `cfg` in one place, and a rule that turns on the platform
        // stays a rule anybody can read from any machine.
        let delta = upright_wheel(
            reported,
            self.window.modifiers.shift_key(),
            bt_platform::host_platform() == bt_platform::HostPlatform::MacOs,
        );
        match self.window.wheel_burst {
            Some((burst, held)) => match burst.plus(delta).filter(|_| held == hand) {
                Some(merged) => self.window.wheel_burst = Some((merged, hand)),
                None => {
                    self.flush_wheel()?;
                    self.window.wheel_burst = Some((WheelBurst::of(delta), hand));
                }
            },
            None => self.window.wheel_burst = Some((WheelBurst::of(delta), hand)),
        }
        Ok(())
    }

    /// Spend whatever the wheel has accumulated, if anything.
    ///
    /// Called from every door that must not run ahead of a notch: the top of
    /// `window_event` for every event that is not itself a notch, and the top of
    /// `about_to_wait`. Free — one `Option` read — for the overwhelming majority
    /// of turns, in which nobody touched the wheel.
    ///
    /// **The station is entered only when there is a notch to spend, and it is
    /// given back on the way out** (T-STATION-SPLIT). It used to be stamped
    /// unconditionally and never restored, and this door stands at the top of
    /// `window_event` — so every keystroke, every press and every resize ran
    /// under the name of a wheel nobody had turned, and the owner's own
    /// recording says so out loud: `held control for 1261 ms — flush_wheel
    /// 1104 ms` on a turn where the hand was typing. `enter`'s own rule
    /// ([`hang_watch::enter`]): a station that stands inside another's function
    /// hands the enclosing one back rather than keeping the rest of it.
    pub(crate) fn flush_wheel(&mut self) -> Result<()> {
        let Some((burst, hand)) = self.window.wheel_burst.take() else {
            return Ok(());
        };
        // **The router walks once for this burst** (T-POINTER-CAPTURE R-4).
        if let Some(position) = self.window.pointer_position {
            self.open_pointer_event(position);
        }
        let leaving = hang_watch::enter(hang_watch::Station::Wheel);
        self.window.wheel_routings = self.window.wheel_routings.saturating_add(1);
        let spent = self.mouse_wheel(burst.delta(), hand);
        hang_watch::at(leaving);
        spent
    }

    /// **One file of a drop, written down the moment the platform hands it
    /// over** (release review 0.4.2 X-10).
    ///
    /// The dispatcher's `DroppedFile` arm, given a name because of the one thing
    /// it does besides pushing a path: **on the file that opens the batch, and
    /// only then, it asks the platform where the cursor is.** This call runs
    /// inside the delivery of the release itself — `IDropTarget::Drop` on
    /// Windows, `performDragOperation:` on macOS — so the hand is still where it
    /// let go of the file, which is the one instant at which the question has a
    /// true answer.
    ///
    /// **Two guards, one each.** The `is_none` here decides whether the *system*
    /// is called at all, so a drop of forty files crosses into Win32 or AppKit
    /// once rather than forty times; [`DropBatch::collect`]'s own match decides
    /// whose answer the batch keeps, so a point offered later could not win even
    /// if one were taken.
    ///
    /// **`pointer_position` is not consulted, deliberately.** The window's cached
    /// pointer is not the drop point and is not even stale in the ordinary sense:
    /// no pointer event is delivered while another application's drag is over
    /// this window, so what is in it is from before the drag began — a different
    /// gesture entirely, quite possibly over a different pane.
    pub(crate) fn collect_dropped_file(&mut self, path: PathBuf) {
        let opening = self.window.dropped_files.is_none();
        let point = opening.then(|| self.platform_pointer_now()).flatten();
        // **And the shell, named here for the same reason the point is** (X-1):
        // the pane under that point, and the tab and the running program it
        // belongs to, are what the hand was aimed at — facts about this instant
        // and not about the turn that spends them. Only on the opening file, so
        // that a drop of forty does not re-aim thirty-nine times.
        // **And a drop is refused outright while the window is asking something**
        // (review 2026-09-17 P1-b). Asked here, on the file that opens the
        // batch, because this runs inside the platform's delivery of the release
        // — the card the file was let go of over is the card that was on screen
        // when it was let go of. Asked *again* at the flush, because a gate can
        // open between the two. See [`Self::a_modal_holds_the_window`].
        let target = opening
            .then(|| {
                (!self.a_modal_holds_the_window())
                    .then(|| self.dropped_files_seat(point))
                    .flatten()
                    .and_then(|seat| self.paste_target(seat))
            })
            .flatten();
        DropBatch::collect(&mut self.window.dropped_files, path, point, target);
    }

    fn mouse_wheel(&mut self, delta: MouseScrollDelta, hand: WheelHand) -> Result<()> {
        // **The text-size carry leaves the window on every notch** (ticket 37) and goes back only
        // if the text-size rung below spends this one: a notch taken by any other route — another
        // surface, no modifier, another modifier — ends the gesture the carry belonged to.
        let text_size_carry = self.window.text_size_aim.take();
        // **And the speed button's** (row 23), on the same terms: only the notch the speed
        // button spends puts it back.
        let rate_carry = self.window.video_rate_carry.take();
        // **The wheel road's opening station** (`BT_MOUSE_TRACE`, §7.60), which
        // is `mouse_input`'s own opening station said in the wheel's words and
        // for its reason exactly: everything a report about a *resized* window
        // needs settled about the frame this notch landed in is read here, once,
        // before any router has had the chance to move it. The pointer is read
        // twice — the live one and the remembered one — because "the hand has
        // not moved since the resize" is a state those two tell apart and
        // nothing else does.
        self.mouse_trace(|| {
            let presentation = self.window.renderer.presentation_geometry();
            let inner = self.window.window.inner_size();
            mouse_trace::WheelEntry {
                pointer: self.window.pointer_position.map(|at| (at.x, at.y)),
                pointer_last_seen: self.window.pointer_last_seen.map(|at| (at.x, at.y)),
                swapchain: presentation.swapchain_size,
                inner: (inner.width, inner.height),
                metrics_scale: self.window.renderer.scale_factor(),
                flushed: delta,
                notches: wheel_zoom_notches(delta),
                events: self.window.wheel_events,
                routings: self.window.wheel_routings,
                alt: self.window.modifiers_held.alt_key(),
                shift: self.window.modifiers_held.shift_key(),
                ctrl: self.window.modifiers_held.control_key(),
                focus_mode: self.window.focus_mode,
            }
            .line()
        });
        // **A notch spends a raised hint card** (§7.1.5e′, user ruling
        // 2026-08-25), and at the very top for `keyboard_input`'s reason: every
        // branch below this line is a surface taking the gesture home, and a
        // card left standing over the thing a notch just did is the failure this
        // surface exists to avoid. The report that settled it is `Ctrl`+wheel
        // zooming a page — a hold that is answered over and over while the card
        // hangs there insisting the hand has forgotten something.
        //
        // It answers nothing and consumes nothing: there is no path from `spend`
        // that can stop a notch, so "the hint never takes a gesture" is
        // structural here exactly as it is on the keyboard.
        self.spend_key_hint()?;
        // **A notch over the card is the card's** (user ruling, 2026-08-14), and
        // it is asked before the dismissal below for the obvious reason: the card
        // is the topmost thing on the glass, and a scroller under the pointer
        // scrolls — the same sentence the strip, the rail, the tree and the
        // preview pane are each answering further down.
        //
        // It goes down `scroll_preview_body`, the pane's own door, so the notch
        // travel, the axis and the clamp are one implementation and not two: a
        // card that scrolled by a different number of pixels per notch than the
        // pane it mirrors would be lying about being the same document.
        // The two overlays below are asked where one hand stands: nothing between them moves it.
        let hand_at = self.window.pointer_position;
        if let Some(position) = hand_at
            && self.file_peek_holds([position.x as f32, position.y as f32])
            && let Some(body) = self.window.file_peek.as_ref().and_then(|peek| peek.body)
        {
            self.mouse_trace(|| "wheel_route taken=overlay at=hover-card".to_owned());
            return self.scroll_preview_body(PreviewSurface::Peek, body, delta);
        }
        // **P149's `document scroll`, capture: true** — "including the tree's
        // own scrolling". Said once, above every branch below, because that is
        // what a capturing listener on the document *is*: whatever this notch
        // turns out to scroll, the card was placed against a row that is about
        // to be somewhere else.
        if self.hide_file_peek() && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        // **A notch over a page's browser profile list scrolls it** (Codex review of
        // T-05-BROWSER-PROFILES, P2; the dropdown rule): the smallest scroller under the hand
        // takes the notch, and the list stands over whatever is under it.
        if let Some(position) = hand_at
            && let Some(frame) = self
                .preview_menu_layout()
                .and_then(|layout| layout.profile_list_frame())
            && position.x as f32 >= frame[0]
            && position.x as f32 <= frame[2]
            && position.y as f32 >= frame[1]
            && position.y as f32 <= frame[3]
        {
            let travel = self.vertical_wheel_travel(delta, frame[3] - frame[1]);
            if self.scroll_preview_profiles(travel)? {
                self.mouse_trace(|| "wheel_route taken=overlay at=profile-list".to_owned());
                return Ok(());
            }
        }
        // A notch behind the scrim is nobody's — scrolling the terminal under a
        // modal is the same violation as clicking it. But the dialog's content
        // no longer always fits: `max-height` plus `overflow-y` is a scroller,
        // and a wheel over a scroller scrolls it, which is the same sentence the
        // strip and the rail are already answering below.
        // The first-run card's body is a scroller too, and a notch anywhere over
        // the card is its own — the dialog's rule above, over a card whose foot
        // is pinned so that the two verbs never scroll away (§7.56).
        if self.window.first_run.is_open() {
            let page = self.first_run_page();
            let travel = self.vertical_wheel_travel(delta, page);
            self.mouse_trace(|| "wheel_route taken=overlay at=first-run".to_owned());
            return self.scroll_first_run(travel);
        }
        if let Some(layout) = self.settings_layout() {
            self.mouse_trace(|| "wheel_route taken=overlay at=settings".to_owned());
            return self.scroll_settings(&layout, delta);
        }
        // **And behind every other modal card, a notch is nobody's** (0.4.5 ticket 57, owner's
        // ruling 2026-09-25): the quit card, the gate, the invitation, the paste card and the
        // restore card are not scrollers, and the sentence above — scrolling the terminal under a
        // modal is the same violation as clicking it — is asked of the one reading of "a modal
        // covers the window" rather than of each card.
        if self.a_modal_covers_the_window() {
            self.mouse_trace(|| "wheel_route taken=overlay at=modal".to_owned());
            return Ok(());
        }
        // **A notch over a notice is nobody's** (user ruling, 2026-08-16). The
        // card is not a scroller and it is not transparent: a wheel that fell
        // through it would scroll the list underneath by a notch aimed at
        // something standing over that list. It is swallowed rather than passed
        // on, which is the same answer a press on the card's body gets.
        if let Some(position) = self.window.pointer_position
            && toast::at(
                &self.window.toast_layouts,
                position.x as f32,
                position.y as f32,
            )
            .is_some()
        {
            self.mouse_trace(|| "wheel_route taken=overlay at=toast".to_owned());
            return Ok(());
        }
        // **A band painted above the panes owns the notch over its own area**
        // (T-STRIP-HOVER-THROUGH, final review 2026-10-04), whether or not it
        // scrolls. The topmost band of `OVER_IN_PANE_TOP_FIRST` under the
        // pointer says what it does with it ([`OverInPane::wheel`]): its own
        // station below answers it (the palette's list, a floating window), or
        // it is swallowed here (a menu, the download sheet) — a notch on a menu
        // must not scroll the terminal under it.
        if let Some(position) = self.window.pointer_position
            && let Some(band) = self.topmost_band_over_in_pane_at(position)
        {
            if band.wheel() == OverWheel::Swallow {
                self.mouse_trace(|| format!("wheel_route taken=overlay at=over-pane {band:?}"));
                return Ok(());
            }
        } else if let Some(position) = self.window.pointer_position
            && let Some(surface) = self.in_pane_surface_at(position)
        {
            // **A notch over a surface inside a pane is nobody's** — the
            // capsule and a notice strip, asked of the one router
            // ([`Self::in_pane_surface_at`]) so the wheel's owner is the
            // hover's and the press's. Neither is a scroller and neither is
            // transparent; a strip with nothing to press claims nothing, so a
            // notch passes through a `Saved` exactly as a hover does.
            self.mouse_trace(|| format!("wheel_route taken=overlay at=in-pane {surface:?}"));
            return Ok(());
        }
        // **A notch over the palette is the palette's** (DESIGN.md §7.55 ⑧,
        // user report 2026-09-03: the box was up, the pointer was on its list,
        // and the *pane behind it* scrolled).
        //
        // The box has no scrim, deliberately — the world stays visible because
        // the reader is aiming rather than answering a dialog. What that must
        // not buy is a notch falling through the glass, which is the same
        // violation as a press falling through it, and the press has been
        // answered since the box was built. So the wheel is asked the same
        // question on the same two rectangles, by the same module, and the
        // answer is opaque over the whole frame: `palette::WheelPart`.
        //
        // Here, under the card, the scrim and the toast and above everything
        // else, because that is where the box is drawn: `refresh_overlay` stages
        // it after the five menus and before the toast, and a surface must take
        // the notches over exactly the pixels it covers.
        if let Some(position) = self.window.pointer_position
            && let Some(layout) = self.window.palette_layout.clone()
            && let Some(part) = palette::wheel_part(&layout, position.x, position.y)
        {
            self.mouse_trace(|| format!("wheel_route taken=overlay at=palette part={part:?}"));
            return match part {
                palette::WheelPart::List => self.scroll_palette_list(&layout, delta),
                // The input line is not a scroller, and the box is not
                // transparent — a toast's own answer, one surface over.
                palette::WheelPart::Field => Ok(()),
            };
        }
        // **A notch over a hosted page is the page's** (web preview slice 1).
        //
        // Under the scrim and under a card, on their own arguments above; over
        // every pane, because the pane a page sits in has no document of its own
        // to move and both axes are the page's exactly as they are in any other
        // browser.
        //
        // **And under a held gesture no page hears the wheel** (T-POINTER-CAPTURE
        // R-10, cut 6): the page is still the layer under the hand, so the notch is
        // its to swallow and nothing beneath it scrolls — the page itself is not
        // the gesture's, and a pane under the page is not where the hand is.
        if let Some(position) = self.window.pointer_position
            && self.page_under_the_hand(position).is_some()
        {
            if self.a_gesture_holds_the_pointer() {
                self.mouse_trace(|| "wheel_route taken=page swallowed=held".to_owned());
                return Ok(());
            }
            let (x, y) = match delta {
                MouseScrollDelta::LineDelta(x, y) => (x, y),
                // A trackpad already speaks pixels, and a notch is 120 of them.
                MouseScrollDelta::PixelDelta(position) => {
                    (position.x as f32 / 120.0, position.y as f32 / 120.0)
                }
            };
            self.mouse_trace(|| "wheel_route taken=page".to_owned());
            self.scroll_web_page(position, x, y);
            return Ok(());
        }
        // A7/A8 — a notch over the tab strip is the strip's. The mock-up gives
        // A floating tree is a scroller too — `#files-flyout .tree {
        // overflow-y: auto }` — and it stands above the panes, so it is asked
        // before any of them (user report, 2026-08-16: neither the peek nor the
        // pinned window would scroll; nothing had ever routed a notch to one).
        // A files float is opaque to the wheel over its whole frame: a notch on
        // its head or foot is spent, not passed to whatever is behind. A buffer
        // float is not answered here — its body is a preview surface and the
        // preview branch below already finds it by that name.
        if let Some(position) = self.window.pointer_position
            && let Some((id, part)) = self.float_hit_at(position)
            && self
                .window
                .float
                .drawn()
                .any(|win| win.epoch == id && win.files().is_some())
        {
            self.mouse_trace(|| format!("wheel_route taken=overlay at=files-float part={part:?}"));
            return match part {
                // `.git-view { overflow-y: auto }` in a window: the second page
                // is a scroller too, and it is the *same* rectangle — which of
                // the two answers a notch depends only on which page this window
                // is on, exactly as it does for a column.
                float::FloatPart::Row(_)
                | float::FloatPart::GitAct { .. }
                | float::FloatPart::Body
                    if self.float_shows_git_page(id) =>
                {
                    self.scroll_float_git_page(id, delta)
                }
                float::FloatPart::Row(_) | float::FloatPart::Body => {
                    self.scroll_float_tree(id, delta)
                }
                _ => Ok(()),
            };
        }
        // `.tabs-inline` `overflow-x: auto`, and a wheel over an overflowing
        // scroller scrolls it; a vertical wheel over a horizontal-only scroller
        // is exactly the case browsers translate into horizontal motion, because
        // most mice have no second axis to offer.
        // R1: the same notch, over whichever axis the tab list is on. A rail is
        // `overflow-y: auto` where the strip is `overflow-x: auto`, and both are
        // "a wheel over a scroller scrolls it".
        if let Some(position) = self.window.pointer_position {
            // §7.1.6b′: the card column is a vertical scroller in **both** tab
            // layouts, so the panel is asked first and the strip only when there
            // is no panel to have been over.
            if self.window.focus_mode || self.window.rail.layout == seats::TabLayoutMode::Vertical {
                // **Asked once and kept** (`BT_MOUSE_TRACE`, §7.60): the line
                // and the branch must read the same answer, and two calls a
                // fraction of a frame apart are two answers.
                let over_the_rail = self.rail_contains(position);
                self.wheel_rail_trace(Instant::now(), position, over_the_rail);
                if over_the_rail {
                    return self.scroll_rail(delta);
                }
            } else if seats::tab_strip_contains(
                self.window
                    .renderer
                    .presentation_geometry()
                    .swapchain_size
                    .0 as f32,
                self.window.renderer.scale_factor() as f32,
                self.platform_chrome(),
                self.window.tabs.len(),
                position.x,
                position.y,
            ) {
                self.mouse_trace(|| "wheel_route taken=tab-strip".to_owned());
                return self.scroll_tab_strip(delta);
            }
        }
        // C28: `.files-tree { overflow-y: auto }` — a notch over a files column
        // is the tree's, which is the same sentence the rail and the strip have
        // just answered. It is asked before the pane router below because that
        // router's answer for a files column is "nobody's", and until this slice
        // gave the column rows that was the truth.
        if let Some(position) = self.window.pointer_position
            && let Some((seat, body)) = seats::files_body_at(
                &self.seat_layout,
                self.window.renderer.scale_factor() as f32,
                self.git_panel_on(),
                position.x,
                position.y,
            )
        {
            // `.git-view { overflow-y: auto }` — the second page is a scroller
            // too, and it is the *same* body: which of the two answers a notch
            // depends only on which page the column is on.
            if self.window.git_pages_shown.contains_key(&seat) {
                self.mouse_trace(|| format!("wheel_route taken=pane at=git-panel seat={seat:?}"));
                return self.scroll_git_panel(seat, body, delta);
            }
            self.mouse_trace(|| format!("wheel_route taken=pane at=files-tree seat={seat:?}"));
            return self.scroll_files_tree(seat, body, delta);
        }
        // A graph is a list before it is a document, and it scrolls like one.
        // Asked before the preview body's own branch because that branch's guard
        // — "the buffer has content" — is false for a graph by construction:
        // there is no text in it to have been read.
        //
        // **On whichever surface the pointer is over.** This narrowed to a seat
        // until 2026-08-20, which was the wheel's share of the blank-window
        // report: a notch over a floating graph fell through to the document
        // branch below and scrolled a body with nothing in it.
        if let Some(position) = self.window.pointer_position
            && let Some((surface, body)) = self.preview_surface_at(position)
        {
            if self.window.git_graphs_shown.contains_key(&surface) {
                self.mouse_trace(|| {
                    format!("wheel_route taken=pane at=git-graph surface={surface:?}")
                });
                return self.scroll_git_graph(surface, body, delta);
            }
            // **A notch over a recording's picture is its volume** (owner's
            // ruling 2026-10-23, row 40), one step a notch as `↑`/`↓` step it —
            // on a pane's or a floating window's picture, off its bar, and only
            // with no modifier held: `Ctrl`-, `Shift`- and `Alt`-wheel go on to
            // the routes that give them their window-wide meanings. Asked before
            // the picture's zoom below, which a recording does not take.
            //
            // **A finger over a recording does nothing** (0.4.9 plan row 117): a
            // pan sliding over the picture or its bar is not asking for the
            // volume, and a recording has nothing else a finger could carry.
            // The recording still owns the gesture: nothing under it scrolls.
            if hand == WheelHand::Finger && self.surface_shows_a_recording(surface) {
                self.mouse_trace(|| {
                    format!("wheel_route taken=pane at=video-finger surface={surface:?}")
                });
                return Ok(());
            }
            // **A notch over a recording's speed button is one speed** (owner's ruling
            // 2026-12-01, row 23), up faster and down slower, stopping at either end; on a
            // pane's or a window's bar, with no modifier held, and asked before the picture
            // because the bar stands on it.
            if self.window.modifiers.is_empty()
                && !wheel_points_sideways(delta)
                && self.wheel_video_rate(
                    surface,
                    [position.x as f32, position.y as f32],
                    rate_carry,
                    WheelBurst::of(delta),
                )?
            {
                self.mouse_trace(|| "wheel_route taken=pane at=video-rate".to_owned());
                return Ok(());
            }
            if self.window.modifiers.is_empty()
                && !wheel_points_sideways(delta)
                && self.wheel_video_picture(
                    surface,
                    [position.x as f32, position.y as f32],
                    wheel_zoom_notches(delta),
                )?
            {
                self.mouse_trace(|| "wheel_route taken=pane at=video-volume".to_owned());
                return Ok(());
            }
        }
        // **A notch over a picture is a zoom** (user ruling 2026-08-16, ticket
        // #60). It is asked beside the document's branch and not inside it,
        // because the two are alternatives and not a special case of one
        // another: a body showing a picture has no scroll to spend a notch on,
        // and a body showing a document has no zoom.
        //
        // The card is not reachable here — a notch over it was answered at the
        // very top of this method and went down the document's door — which is
        // half of what keeps the glance at `Fit`; the other half is
        // [`surface_takes_image_zoom`], which would decline anyway.
        if let Some(position) = self.window.pointer_position
            && let Some((surface, _)) = self.preview_surface_at(position)
            && let Some((body, image_px)) = self.preview_image_geometry(surface)
        {
            // **A finger over a picture moves it** (0.4.9 plan row 117): the zoom
            // is a wheel's answer, and a pan asks to carry the picture the way
            // the finger went, one pixel for one, as a drag of it does, and
            // nothing at all where the picture fits and has nowhere to go. The
            // picture is still the gesture's owner either way: nothing under it
            // scrolls.
            if hand == WheelHand::Finger {
                let travel = [
                    self.wheel_travel(delta, body[2] - body[0], true),
                    self.wheel_travel(delta, body[3] - body[1], false),
                ];
                let zoom = self.preview_image_zoom(surface);
                self.mouse_trace(|| {
                    format!("wheel_route taken=pane at=image-pan surface={surface:?}")
                });
                if let Some(carried) = image_finger_pan(zoom, travel, body, image_px) {
                    self.set_preview_image_zoom(surface, carried)?;
                }
                return Ok(());
            }
            let notches = wheel_zoom_notches(delta);
            let zoom = image_zoom_notch(
                self.preview_image_zoom(surface),
                notches,
                body,
                image_px,
                [position.x as f32, position.y as f32],
            );
            self.mouse_trace(|| {
                format!("wheel_route taken=pane at=image-zoom surface={surface:?}")
            });
            self.set_preview_image_zoom(surface, zoom)?;
            return Ok(());
        }
        // `.preview-body { overflow: auto }` (mock-up 597) — and the same
        // sentence again. Asked here, beside the tree's, because it is the same
        // kind of answer: a pane whose body is a scroller, which the router
        // below has no vocabulary for.
        if let Some(position) = self.window.pointer_position
            && let Some((surface, body)) = self.preview_surface_at(position)
            && self
                .preview_buffer_on(surface)
                .is_some_and(|buffer| buffer.content().is_some())
        {
            self.mouse_trace(|| {
                format!("wheel_route taken=pane at=preview-body surface={surface:?}")
            });
            return self.scroll_preview_body(surface, body, delta);
        }
        // A notch belongs to the pane it is over. With one terminal that is the
        // terminal or nothing, which is what this guard has always said; with a
        // fleet it is whichever terminal pane the pointer is in, and a notch
        // over a preview showing something that does not scroll is still
        // nobody's.
        //
        // Routing by the pointer rather than by focus is what the rest of the
        // desktop does, and it is the only reading that lets you read a build
        // log in one pane while typing in the other — which is the reason to
        // have two panes at all.
        //
        // **The seat comes back with the story of how it was chosen**
        // (`BT_MOUSE_TRACE`, §7.60). Which of the three ways it was is exactly
        // what separates `terminal-pane` from `focused-leaf-fallback` on the
        // route line below, and it is a fact only this match knows.
        let (target_seat, seat_from) = match self.window.pointer_position {
            Some(position) => match seats::pane_at(&self.seat_layout, position.x, position.y) {
                Some(seat) if self.sessions.contains_key(&seat) => (seat, "pointer"),
                // Over a pane that is not a terminal: nobody's notch.
                Some(seat) => {
                    self.mouse_trace(|| {
                        format!("wheel_route taken=nobody at=not-a-terminal seat={seat:?}")
                    });
                    return Ok(());
                }
                // Off every pane — before the pointer has ever moved, a lone
                // leaf still scrolls exactly as it always has.
                None if self.seats.is_lone_terminal() => (self.focused_leaf, "lone-terminal"),
                None => {
                    self.mouse_trace(|| "wheel_route taken=nobody at=off-every-pane".to_owned());
                    return Ok(());
                }
            },
            None => (self.focused_leaf, "no-pointer"),
        };
        // What a notch that stays in this window is called. The pointer having
        // chosen the pane and the window having fallen back to the leaf it is
        // focused on are the same scroll and two different findings — candidate
        // (c) of the resize report is precisely the second one happening where
        // the first was meant to.
        let local_route = if seat_from == "pointer" {
            "terminal-pane"
        } else {
            "focused-leaf-fallback"
        };
        // **Nobody's notch**, which is the sentence three arms above already
        // write about a pane that is not a terminal — reached here by the two
        // arms that fall back to `focused_leaf`, because on a tab with no shell
        // that seat is a column or a preview (§7.1.6h). Asked once, after the
        // routing, so the fallbacks do not each have to repeat the condition.
        // Every chrome scroller — the strip, the rail, the settings sheet, a
        // floating tree, a preview body — has already had its turn above this,
        // so what is being declined here is only the terminal's own.
        let Some(target_leaf) = self.sessions.get(&target_seat) else {
            self.mouse_trace(|| {
                format!(
                    "wheel_route taken=nobody at=no-shell seat={target_seat:?} \
                     seat_from={seat_from}"
                )
            });
            return Ok(());
        };
        let (cell_subpixels, target_rows) = (
            target_leaf.view.projection.cell_height_subpixels().get() as f64,
            target_leaf.session.proposed_grid().rows.get() as f64,
        );
        // Scrolling moves the content the flyout was anchored to; the transient peek dissolves.
        self.dismiss_peek()?;
        // **The text-size rung** (ticket 37; `docs/RULES.md` row 28): the exact `Ctrl` (`⌘` on a
        // Mac) over a terminal steps that pane's text size. After terminal targeting — the pane
        // the road already chose, the focused-leaf fallback included — and **before** the
        // math-block pan and `wheel_route`, so a formula under the pointer cannot swallow the
        // gesture and a program reading the mouse does not get the report: the `Ctrl` bit of an
        // SGR wheel report is not delivered on either screen. Only the vertical component
        // steps; a report with none falls through to the routes below. Keyboard focus does not
        // move.
        if wheel_steps_text_size(self.window.modifiers, bt_platform::host_platform(), delta) {
            let at = LeafId {
                tab: self.window.tabs[self.window.active_tab].id,
                seat: target_seat,
            };
            let rung = self.pane(target_seat).view.text_scale;
            let (step, count) = TextSizeAim::notch(
                text_size_carry,
                &mut self.window.text_size_aim,
                at,
                delta,
                rung,
            );
            self.mouse_trace(|| {
                format!(
                    "wheel_route taken=text-size at=terminal seat={target_seat:?} \
                     seat_from={seat_from} step={step:?} count={count}"
                )
            });
            if count == 0 {
                return Ok(());
            }
            return self.step_pane_text_scale(target_seat, step, count);
        }
        // One physical event, two currencies. Local routes scroll by exact subpixels (stage C of
        // the pixel-scroll plan); forwarding routes speak whole wheel lines because that is the
        // application protocol. Route is decided first, then only that route's accumulator moves.
        // The notch belongs to the pane under the pointer, so the currency it is
        // converted into is *that* pane's: its cell height, and — for the "one
        // screen at a time" wheel setting — its own row count. Reading the
        // focused leaf's through the deref would scroll a hovered pane by a page
        // of somebody else's window, and the two stop agreeing the moment a
        // split is uneven.
        let event_subpixels = match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                let multiplier =
                    match recoverable_wheel_scroll_amount(bt_platform::wheel_scroll_amount()) {
                        bt_platform::WheelScrollAmount::Lines(lines) => lines as f64,
                        bt_platform::WheelScrollAmount::Page => target_rows,
                    };
                f64::from(y) * multiplier * cell_subpixels
            }
            MouseScrollDelta::PixelDelta(position) => {
                position.y * bt_viewport::SUBPIXELS_PER_PX as f64
            }
        };
        if let Some((_, math_hit)) = self.math_hit() {
            // A hovered math block pans by whole pixels derived from the same exact motion, so
            // trackpads feel identical over blocks and text. The commit is tentative: nothing is
            // taken from the local accumulator until the block actually scrolls, because a
            // non-scrollable block falls through to the ordinary routes with the event intact.
            let mut tentative = self.window.local_wheel_subpixel_remainder + event_subpixels;
            let take_px = drain_whole_units(&mut tentative, bt_viewport::SUBPIXELS_PER_PX as f64);
            let delta_px = i32::try_from(-take_px).unwrap_or(0);
            if delta_px == 0 {
                self.window.local_wheel_subpixel_remainder = tentative;
                self.mouse_trace(|| {
                    format!(
                        "wheel_route taken={local_route} at=math-block-carried \
                         seat={target_seat:?} seat_from={seat_from}"
                    )
                });
                return Ok(());
            }
            let horizontal = if self.window.modifiers.shift_key() {
                delta_px
            } else {
                0
            };
            let vertical = if self.window.modifiers.shift_key() {
                0
            } else {
                delta_px
            };
            // The anchor came from the pane under the pointer, so the block that
            // pans has to be that pane's too — asking the focused session to
            // scroll another pane's block would find no such block, or worse,
            // one that happens to share an anchor.
            let active = self.window.active_tab;
            if self.window.tabs[active]
                .sessions
                .get_mut(&target_seat)
                .is_some_and(|TerminalPane { session: leaf, .. }| {
                    leaf.model_port_scroll_math_block(&math_hit.anchor, horizontal, vertical)
                })
            {
                self.window.local_wheel_subpixel_remainder = tentative;
                self.mouse_trace(|| {
                    format!(
                        "wheel_route taken={local_route} at=math-block seat={target_seat:?} \
                         seat_from={seat_from}"
                    )
                });
                return self.publish_interaction_frame();
            }
        }
        let modes = self.leaf_terminal_modes(target_seat);
        let target_is_scrolled = self.pane(target_seat).view.projection.is_scrolled();
        let route = wheel_route(self.window.modifiers.shift_key(), modes, target_is_scrolled);
        // **The last word on this notch** (`BT_MOUSE_TRACE`, §7.60), written
        // above the four arms rather than inside them: what a reader is asking
        // by this point is which *surface* took the gesture home, and all four
        // arms are the terminal's — they differ only in the currency it is
        // spent in, which `route` says on the same line.
        self.mouse_trace(|| {
            let taken = match route {
                WheelRoute::MouseReport | WheelRoute::ArrowKeys => "pty",
                WheelRoute::Local => local_route,
                WheelRoute::Nothing => "nobody",
            };
            format!(
                "wheel_route taken={taken} at=terminal route={route:?} seat={target_seat:?} \
                 seat_from={seat_from}"
            )
        });
        match route {
            WheelRoute::MouseReport => {
                // Mouse-protocol wheel reports are per-notch, never per-system-scroll-line: the
                // application applies its own lines-per-event step, so multiplying by the Windows
                // wheel setting had TUIs (user report 2026-08-01: Claude Code transcript) scrolling
                // three times too far per notch.
                let notches = self.take_forward_wheel_notches(target_seat, delta);
                if notches == 0 {
                    self.mouse_trace(|| "wheel_pty leave=no-whole-notch".to_owned());
                    return Ok(());
                }
                // The cell under the pointer *in the pane being addressed*. A hit
                // taken from anywhere else would be a row and a column measured in
                // one grid and delivered to another.
                let Some(hit) = self.forwarded_mouse_hit_in(target_seat) else {
                    self.mouse_trace(|| {
                        format!("wheel_pty leave=no-cell-under-the-pointer seat={target_seat:?}")
                    });
                    return Ok(());
                };
                let button = if notches > 0 {
                    input::MouseProtocolButton::WheelUp
                } else {
                    input::MouseProtocolButton::WheelDown
                };
                let one = input::mouse_bytes(
                    modes.sgr_mouse,
                    button,
                    input::MouseProtocolEvent::Press,
                    hit.row,
                    hit.column,
                    self.window.modifiers,
                );
                // On the wire a notch *is* a press (SGR button 64/65, with no release of its own),
                // so "presses count" already covered it. Spelled at this door rather than in the
                // helper, because the helper it shares with a pointer sweep carries two semantics
                // and only one of them is an answer (`attention` plan §11.3).
                self.answer_attention(target_seat, UserInputKind::MouseWheel);
                self.send_mouse_input_to(
                    target_seat,
                    &one.repeat(notches.unsigned_abs() as usize),
                    "forward SGR mouse wheel to PTY",
                )
            }
            WheelRoute::ArrowKeys => {
                let lines = self.take_forward_wheel_lines(target_seat, delta);
                if lines == 0 {
                    self.mouse_trace(|| "wheel_pty leave=no-whole-line".to_owned());
                    return Ok(());
                }
                // The addressed shell's own cursor mode. `ESC O A` and `ESC [ A`
                // are different bytes, and which one a program understands is a
                // fact about *that* program — a hovered vim judged by the focused
                // shell's mode would be sent letters to print.
                let bytes = input::alternate_scroll_bytes(
                    lines,
                    self.leaf_application_cursor_mode(target_seat),
                );
                self.answer_attention(target_seat, UserInputKind::MouseWheel);
                self.send_mouse_input_to(
                    target_seat,
                    &bytes,
                    "forward alternate-screen wheel to PTY",
                )
            }
            WheelRoute::Local => match self.wheel_columns(target_seat, delta) {
                Some(columns) => self.scroll_seat_by_columns(target_seat, columns),
                None => self
                    .scroll_view_exact_in(target_seat, event_subpixels)
                    .map(|_| ()),
            },
            WheelRoute::Nothing => Ok(()),
        }
    }

    /// Whole-line quantization for the alternate-scroll emulation route: arrow-key emulation
    /// mirrors the local scroll distance, so the system lines-per-notch setting applies here.
    /// Fractional motion parks in the forwarding accumulators, never the local subpixel one.
    ///
    /// `seat` is the pane being addressed, because "one screen at a time" is a
    /// number of rows and rows are per pane. Reading the focused leaf's count
    /// would send a hovered half-height pane a full window's worth of arrows.
    fn take_forward_wheel_lines(&mut self, seat: SeatId, delta: MouseScrollDelta) -> i32 {
        self.forward_wheel_remainders_for(seat);
        match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                let multiplier =
                    match recoverable_wheel_scroll_amount(bt_platform::wheel_scroll_amount()) {
                        bt_platform::WheelScrollAmount::Lines(lines) => lines as f64,
                        bt_platform::WheelScrollAmount::Page => self.leaf_wheel_rows(seat),
                    };
                self.window.line_wheel_remainder += f64::from(y) * multiplier;
                drain_whole_units(&mut self.window.line_wheel_remainder, 1.0) as i32
            }
            MouseScrollDelta::PixelDelta(position) => {
                self.window.pixel_wheel_remainder += position.y;
                // The addressed pane's own row (ticket 37): a pane at 150 % owes a line of
                // arrows for every 150 %-tall row of travel, not for every window-sized one.
                let cell_px = self.pane(seat).view.metrics.cell_height_px as f64;
                drain_whole_units(&mut self.window.pixel_wheel_remainder, cell_px) as i32
            }
        }
    }

    /// **The forwarding remainders belong to one pane** (ticket 37).
    ///
    /// A fraction of a row turned over one pane is a fraction of *that* pane's row; carried to a
    /// pane at another text size it would be a fraction of a different length. So the three
    /// forwarding remainders start from nothing whenever the addressed pane changes. The
    /// currencies already keep apart — lines, notches and pixels each have their own.
    fn forward_wheel_remainders_for(&mut self, seat: SeatId) {
        let active = self.window.tabs[self.window.active_tab].id;
        let target = LeafId { tab: active, seat };
        if self.window.forward_wheel_target != Some(target) {
            self.window.forward_wheel_target = Some(target);
            self.window.line_wheel_remainder = 0.0;
            self.window.notch_wheel_remainder = 0.0;
            self.window.pixel_wheel_remainder = 0.0;
        }
    }

    /// Per-notch quantization for the mouse-protocol route: one wheel report per detent, the
    /// xterm convention every TUI calibrates its own scroll step against. Pixel travel (a
    /// trackpad, a finger's pan) emits one report per accrued **notch** of travel, a notch being
    /// as tall as the local road makes one ([`pixels_per_reported_notch`], 0.4.9 plan row 117):
    /// the program scrolls its own step per report, the step it calibrates against a detent, so a
    /// report per *cell* had a finger scrolling vim or htop three rows for every row it moved.
    ///
    /// `seat` is the pane being addressed (ticket 37): the notch is *that* pane's cell times the
    /// system's lines per notch, and *that* pane's rows for "one screen at a time".
    fn take_forward_wheel_notches(&mut self, seat: SeatId, delta: MouseScrollDelta) -> i32 {
        self.forward_wheel_remainders_for(seat);
        match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                self.window.notch_wheel_remainder += f64::from(y);
                drain_whole_units(&mut self.window.notch_wheel_remainder, 1.0) as i32
            }
            MouseScrollDelta::PixelDelta(position) => {
                self.window.pixel_wheel_remainder += position.y;
                let cell_px = self.pane(seat).view.metrics.cell_height_px as f64;
                let notch_px = pixels_per_reported_notch(
                    recoverable_wheel_scroll_amount(bt_platform::wheel_scroll_amount()),
                    cell_px,
                    self.leaf_wheel_rows(seat),
                );
                drain_whole_units(&mut self.window.pixel_wheel_remainder, notch_px) as i32
            }
        }
    }

    /// How many **columns** a local notch moves this pane's window, or `None` when
    /// this notch is not the horizontal axis's at all.
    ///
    /// `None` is the answer for every pane that has been drawn by this product
    /// until now, and that is the point: the question [`wheel_axis`] settles is
    /// asked only where there are two axes to settle it between.
    ///
    /// **A notch travels the same distance whichever way it is turned.** The
    /// vertical notch moves the system's lines-per-notch times the cell's
    /// *height*; the same physical distance sideways is that many pixels divided
    /// by the cell's *width*, which on this product's default face is about twice
    /// as many columns as rows. That is `scroll_tab_strip`'s rule quoted where it
    /// belongs — *"a notch that changed length depending on what it was over is a
    /// distance the hand has to relearn at every surface"* — and it is why the
    /// number here is derived from the metrics rather than picked. The "one
    /// screen at a time" setting means one screenful on this axis too, which is
    /// the window's own width in columns.
    ///
    /// The remainder is kept across events for [`WheelBurst`]'s reason: a
    /// high-resolution wheel and a precision touchpad send a detent as a run of
    /// small reports, and rounding each of them alone throws the whole detent
    /// away a sixth at a time.
    fn wheel_columns(&mut self, seat: SeatId, delta: MouseScrollDelta) -> Option<i32> {
        let axis = self.pane(seat).view.projection.horizontal();
        // A report the platform put on the x axis says what it means, and
        // [`wheel_points_sideways`] is where this window decides that — the
        // sentence about a hand not being straight now governs both arms of the
        // report rather than the pixel one alone.
        let sideways = wheel_points_sideways(delta);
        // **Rows this gesture is the only way to reach** — [`wheel_axis`]'s first
        // half, read off the pane. On the alternate screen the plain wheel is the
        // program's, so the rows a typeset formula pushed above this pane answer
        // to `Shift` and to nothing else; on the primary screen they are a plain
        // notch away and the key is free to name the other axis.
        let shift_only_rows = self.leaf_terminal_modes(seat).alternate_screen
            && self.pane(seat).view.projection.has_displaced_rows();
        if wheel_axis(
            self.window.modifiers.shift_key(),
            sideways,
            shift_only_rows,
            axis.max_x_origin().0 > 0,
        ) != WheelAxis::Columns
        {
            return None;
        }
        // The pane's own cell (ticket 37): a column is as wide as this pane draws it.
        let metrics = self.pane(seat).view.metrics;
        let cell_width = f64::from(metrics.cell_width_px).max(1.0);
        let travel = match delta {
            MouseScrollDelta::LineDelta(x, y) => {
                // Turning the wheel away from the hand goes *back* — up a
                // document, and left along a line. A horizontal report already
                // points the way it means and is taken as it stands.
                let notches = if sideways {
                    f64::from(x)
                } else {
                    -f64::from(y)
                };
                let per_notch =
                    match recoverable_wheel_scroll_amount(bt_platform::wheel_scroll_amount()) {
                        bt_platform::WheelScrollAmount::Lines(lines) => {
                            (f64::from(lines) * f64::from(metrics.cell_height_px) / cell_width)
                                .max(1.0)
                        }
                        bt_platform::WheelScrollAmount::Page => f64::from(axis.viewport_columns()),
                    };
                notches * per_notch
            }
            MouseScrollDelta::PixelDelta(position) => {
                let pixels = if sideways { position.x } else { -position.y };
                pixels / cell_width
            }
        };
        self.window.local_wheel_column_remainder += travel;
        let take = drain_whole_units(&mut self.window.local_wheel_column_remainder, 1.0);
        // `Some(0)` and not `None`: a report too small to move a column is still
        // this axis's report, and handing it back would spend it on the other one.
        Some(i32::try_from(take).unwrap_or(0))
    }

    /// **Whether a gesture is holding the pointer** — the one fact
    /// [`Self::web_page_at`] subtracts before it looks at any rectangle, and the
    /// one every hover intent asks before it arms (T-POINTER-CAPTURE R-7, cut 6).
    ///
    /// "A gesture in flight is not a hover" is already this window's rule for
    /// the chevron clocks, the tooltip and the layout peek; this is the same
    /// sentence said to the one surface this window does not paint. A hosted
    /// page is a document inside a pane, and a document answers the pointer when
    /// the pointer is *over* it — but a pointer with a press still open on it
    /// belongs to whatever that press began on, wherever it has since travelled.
    ///
    /// **Every gesture in the slot** (T-POINTER-CAPTURE cut 3): a capture, of any
    /// owner, holds the pointer until its release reaches it, and its release
    /// always does (`Self::release_capture` is asked before every layer), so the
    /// predicate is the slot and cannot stick. **In whichever window it was
    /// latched** (cut 6, R-7): the slot is the application's, so a gesture held in
    /// one window freezes the hover of another — which on macOS, where the other
    /// window can still hear the pointer, is the difference.
    pub(in crate::runtime) fn a_gesture_holds_the_pointer(&self) -> bool {
        self.app.pointer_capture.is_some()
    }

    /// How far one wheel event moves a vertical scroller, in physical pixels.
    ///
    /// The system's own "lines per notch" measured against the terminal's line,
    /// because that is the height Windows is answering about; `page` is what the
    /// user's "one screen at a time" setting means for *this* scroller, and it is
    /// the caller's to supply since only the caller knows how tall its viewport
    /// is. Shared by every vertical scroller in the chrome so a notch means the
    /// same distance in all of them.
    /// **How tall one line is in this window** — the unit every chrome scroller
    /// converts a wheel notch into.
    ///
    /// Read off the renderer's metrics rather than off a shell's projection, and
    /// the difference matters twice. It is *correct*: the strip, the rail and
    /// the settings sheet are not scrolling a terminal, and what they want is
    /// "one of this product's lines" — the number the metrics own and every
    /// projection is derived from, so the two agree by construction rather than
    /// by coincidence. And it is *total*: a tab with no shell has no projection
    /// to ask (§7.1.6h), and a rail that stopped scrolling because the tab
    /// beside it happened to be a folder would be a scroller whose behaviour
    /// depended on something the reader cannot see.
    pub(crate) fn line_height_subpixels(&self) -> std::num::NonZeroI64 {
        // **The chrome's scroll distance, not a pane's** (ticket 37): the Settings size at window
        // scale, through the named base interface. A strip or a list that scrolled by the focused
        // pane's row height would scroll further every time that pane's text grew.
        self.window.renderer.base_metrics().cell_height_subpixels()
    }

    /// The glance card's anchor and face for the tick the crest is on, if a rail
    /// is hot.
    fn command_tick_anchor(&self) -> Option<(tooltip::TooltipAnchorId, tooltip::TipFace)> {
        self.command_tick_card().map(|(id, _, _, face)| (id, face))
    }

    /// **The row under the pointer, if a glance may arm over it** — the one hover
    /// intent whose exclusion is asked of the row rather than of the window (user
    /// ruling 2026-09-07; see [`glance_may_arm`]).
    ///
    /// The hit test runs either way, because it is the hit test that says *which*
    /// row, and which row is the whole of the question. `None` is what
    /// [`Self::observe_file_peek`] is told when nothing may arm, which is how it
    /// learns to let go of a card — a call skipped instead would leave one on the
    /// glass over a row the hand left when the menu came up.
    fn glancing_row_at(&mut self, position: PhysicalPosition<f64>) -> Option<(RowHost, usize)> {
        let held = HoverFloat::holding(|who| self.hover_float_is_up(who));
        let row = self.row_under(position)?;
        let in_the_flyout =
            matches!(row.0, RowHost::Float(id) if self.window.float.peek_id() == Some(id));
        glance_may_arm(held, in_the_flyout).then_some(row)
    }

    /// D40: pressing anywhere in a pane moves the layout focus there.
    ///
    /// Anywhere at all — the head, the terminal's own body, a preview's body —
    /// which is what `document.querySelectorAll(".pane")` listening for `click`
    /// means at mock-up 5823-5834. It runs *above* the chrome router and never
    /// consumes the press: focus is what the press means in addition to whatever
    /// else it meant, and a press in a terminal still has a selection to start.
    ///
    /// This is the second half that comment promised. Layout focus is still the
    /// solver's input to W2 and to the collapse order, and it still moves for a
    /// press on any leaf; but a tab now holds a shell per terminal leaf, so a
    /// press in a terminal pane also moves the *keyboard* there — the caret, the
    /// selection and the IME follow the hand, because there is now somewhere for
    /// them to follow it to.
    ///
    /// Keyboard focus moves only for a terminal pane. Pressing a files column or
    /// a preview must not take the keyboard away from the shell you were typing
    /// in and hand it to a pane that cannot accept a keystroke — so those move
    /// layout focus alone, exactly as before.
    ///
    /// It runs above the router and consumes nothing, which is what makes the
    /// ordering work: focus lands first, and the same press then starts its
    /// selection in the pane it just focused, through the ordinary path.
    pub(crate) fn focus_pane_at(&mut self, position: PhysicalPosition<f64>) -> Result<()> {
        let Some(seat) = seats::pane_at(&self.seat_layout, position.x, position.y) else {
            return Ok(());
        };
        // Keyboard first, and independently of whether layout focus moved: the
        // two can already disagree when a pane was focused by other means.
        self.take_keyboard_into(seat)?;
        // **D40's rule, now that there is a second kind of thing to focus.**
        // Pressing a pane is how you say "type here", and a files column is
        // somewhere you can type — arrows and Enter are its whole vocabulary. So
        // the press lends it the keyboard, and a press anywhere else takes the
        // keyboard straight back to the shell that never stopped being
        // `focused_leaf`. Nothing is consumed: this runs above the router, and
        // the same press goes on to land on the row it was aimed at.
        //
        // **A press, so no ring** (`:focus-visible`, 2026-08-12). This is rule ①
        // and it is the one that fires most: clicking a row is how a selection is
        // usually made, and the hand that made it does not need to be told which
        // list it was in. It reaches here even when the column *already* had the
        // keyboard — the owner does not move, the ring goes out, and the frame is
        // owed for that alone.
        let files = self.window.tabs[self.window.active_tab]
            .files
            .contains_key(&seat);
        if self.set_files_keyboard(files.then_some(seat), FilesFocusArrival::Pointer) {
            self.refresh_chrome();
        }
        // **And a press on a pane takes the keyboard back from every float**
        // (§7.34, user ruling 2026-08-27: 「点回 pane 键盘必回来」). The line
        // above is the same sentence for the other surface that borrows the
        // keyboard, and this one was missing: `float::FloatHost`'s focus bit was
        // written by three doors and cleared by none, so a single preview float
        // — a video card dragged out by its head, a page popped out of the
        // layout — made `preview_keyboard_surface` answer `Some` for ever after,
        // and `KeyboardOwner::preview` is read off that. Every key in the window
        // then went to `preview_browse_key` and the shell under the reader's
        // hand received nothing at all.
        //
        // Reached only for a press the floats did not take: `press_float` and
        // the float's own page arm both return from `mouse_input` above the
        // chrome router this runs in, so "a press that got here" and "a press
        // outside every float" are the same press.
        //
        // A frame is owed when it changes something, on `raise`'s own terms: the
        // bit is not drawn (`focus_ring: false`), but the *caret* is — a shell
        // that has the keyboard back blinks again, which is `keyboard_owner`
        // reading this same answer one rung further out.
        if self.window.float.blur() && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        self.settle_focus_on(seat)
    }

    /// A press on a terminal pane's foot mark.
    ///
    /// Returns whether the press was the bar's. **One gesture and not two**: the
    /// vertical bar's press has a second arm because a click in its reserved lane
    /// pages the view, and there is no reserved lane here to pay for that. Every
    /// press this declines goes on to the pane, which is the ruling.
    fn press_terminal_column_thumb(&mut self, position: PhysicalPosition<f64>) -> Result<bool> {
        let Some((seat, bar)) = self.terminal_column_bar_under(position) else {
            return Ok(false);
        };
        let at = [position.x as f32, position.y as f32];
        self.terminal_column_hover = Some(seat);
        self.latch_terminal_column_drag(TerminalColumnDrag {
            seat,
            grab: bar.grip(at[0]),
        });
        self.wake_terminal_column(seat);
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// The pointer travelling with a foot mark in hand.
    fn drag_terminal_column_thumb(&mut self, position: PhysicalPosition<f64>) -> Result<bool> {
        let Some(drag) = self.held_terminal_column_drag().copied() else {
            return Ok(false);
        };
        // The gesture's own pane, not the one under the pointer, and re-derived
        // every move: history evicted under the hand shortens the axis, and a
        // gesture holding the geometry it started with would drift off the text.
        let Some(bar) = self.terminal_column_bar(drag.seat) else {
            // The widest line was evicted, or the program went full screen under
            // the hand. The gesture owns the pointer until the button comes up;
            // there is simply nothing left for it to move.
            return Ok(true);
        };
        let wanted = ContentColumn(bar.dragged_to(position.x as f32, drag.grab));
        self.scroll_seat_to_column(drag.seat, wanted)?;
        Ok(true)
    }

    /// A press in a terminal pane's lane.
    ///
    /// Returns whether the press was the bar's. Two gestures, told apart by
    /// where in the lane the press landed and by nothing else: on the thumb it
    /// takes hold of it, and anywhere else on the track it pages toward the
    /// press — the platform's convention, and
    /// [`crate::termscroll::TerminalScrollBar::paged_from`] owns both halves of it.
    fn press_terminal_thumb(&mut self, position: PhysicalPosition<f64>) -> Result<bool> {
        let Some((seat, bar)) = self.terminal_bar_under(position) else {
            return Ok(false);
        };
        let at = [position.x as f32, position.y as f32];
        self.terminal_thumb_hover = Some(seat);
        if bar.thumb_holds(at) {
            self.latch_terminal_thumb_drag(TerminalThumbDrag {
                seat,
                // Where in the thumb the hand took hold, so the mark stays under
                // the pointer rather than jumping its top edge there.
                grab: bar.grip(at[1]),
            });
            self.woke_terminal_thumb(seat)?;
            return Ok(true);
        }
        let offset = self
            .sessions
            .get(&seat)
            .map_or(0, |leaf| leaf.view.projection.scroll_offset_subpixels());
        self.scroll_seat_to_subpixels(seat, bar.paged_from(offset, at[1]))?;
        Ok(true)
    }

    /// The pointer travelling with a terminal thumb in hand.
    ///
    /// The bar is re-derived from the current projection on every move — output
    /// arriving under the hand lengthens the document, and a gesture holding a
    /// copy of the geometry it started with would drift away from the text it is
    /// scrolling.
    fn drag_terminal_thumb(&mut self, position: PhysicalPosition<f64>) -> Result<bool> {
        let Some(drag) = self.held_terminal_thumb_drag().copied() else {
            return Ok(false);
        };
        // The gesture's own pane, not the one under the pointer: a hand that has
        // left the pane it took hold in is still holding that pane's thumb.
        let Some(bar) = self.terminal_scroll_bar(drag.seat) else {
            // The scrollback stopped overflowing, or the program went full
            // screen under the hand. The gesture still owns the pointer until
            // the button comes up; there is simply nothing left for it to move.
            return Ok(true);
        };
        self.scroll_seat_to_subpixels(drag.seat, bar.dragged_to(position.y as f32, drag.grab))?;
        Ok(true)
    }

    /// Light the lane the pointer is in, and put the last one out.
    pub(crate) fn note_terminal_thumb_hover(
        &mut self,
        position: Option<PhysicalPosition<f64>>,
    ) -> Result<()> {
        let over = position
            .and_then(|position| self.terminal_bar_under(position))
            .map(|(seat, _)| seat);
        // The clock is bumped whether or not the hover changed: a pointer moving
        // about inside the lane has a standing reason to keep the mark up, and
        // the rest it will eventually fade from is measured from the last moment
        // it was in there.
        if let Some(seat) = over {
            self.wake_terminal_thumb(seat);
        }
        if over == self.terminal_thumb_hover {
            return Ok(());
        }
        if let Some(seat) = self.terminal_thumb_hover {
            self.wake_terminal_thumb(seat);
        }
        self.terminal_thumb_hover = over;
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// The payload one row would travel as, or `None` for a row that is not a
    /// node (P81, and [`files::TreeRow::is_node`]'s own rule).
    ///
    /// A notice row is a *sentence* — "Loading …", "Empty", a permission fault —
    /// and it has no identity to carry. A cycle row is a directory that refuses
    /// to open, and it is a real place, so it travels as one.
    fn row_payload(&mut self, host: RowHost, key: &str) -> Option<RowPayload> {
        let (root, rows) = self.host_rows(host)?;
        let row = rows.iter().find(|row| row.key == key)?;
        let kind = match row.kind {
            files::RowKind::File => RowPayloadKind::File,
            files::RowKind::Directory { .. } | files::RowKind::Cycle => RowPayloadKind::Folder,
            files::RowKind::Notice(_) => return None,
        };
        // An unrooted column can draw rows but cannot say where they are, and a
        // payload without a path is a drag that has nothing to hand over.
        (!root.is_empty()).then(|| RowPayload {
            kind,
            path: files::full_path(&root, key),
            name: row.name.clone(),
        })
    }

    /// The summary card's box this frame, or `None` when no quit is asking.
    ///
    /// [`Self::dirty_gate_layout`]'s shape with one difference that matters: the
    /// names are read off the transaction rather than re-derived from the pools,
    /// because they span every window and this borrow holds one. See
    /// [`crate::quit::Quit::names`].
    pub(crate) fn quit_card_layout(&mut self) -> Option<restore::QuitLayout> {
        let quit = self.app.quit.as_ref()?;
        if !quit.is_asking() {
            return None;
        }
        // **One line per file** (B1), through the same maker the gate uses: the
        // card is about a list, and a list drawn as a wrapped sentence is a list
        // nobody can count. **And what is running, last** (0.4.10 plan row 87, part 87e;
        // the coordinator's item 14): one card, the running-work line under the names.
        let work = quit.card_running_work();
        let mut lines = restore::unsaved_lines(quit.names());
        lines.extend(crate::i18n::quit_running_work(work.agents, work.commands));
        let words = restore::quit_card_words(
            quit.card(),
            matches!(quit.reason(), crate::quit::Reason::UpdateRestart { .. }),
        );
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        let (width, height) = (width as f32, height as f32);
        let scale = self.window.renderer.scale_factor() as f32;
        let room = restore::content_width(width, scale);
        let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
        let message_lines = lines
            .iter()
            .flat_map(|line| {
                restore::wrap(line, room, |run| {
                    renderer.measure_chrome_text(gpu, run, restore::SUB_FONT_LOGICAL_PX * scale)
                })
            })
            .collect();
        let content = restore::QuitContent {
            words,
            message_lines,
            save_text_width: words.saves.then(|| {
                renderer.measure_chrome_text(
                    gpu,
                    restore::quit_save_text(),
                    restore::BUTTON_FONT_LOGICAL_PX * scale,
                )
            }),
            cancel_text_width: renderer.measure_chrome_text(
                gpu,
                restore::gate_cancel_text(),
                restore::BUTTON_FONT_LOGICAL_PX * scale,
            ),
            leave_text_width: renderer.measure_chrome_text(
                gpu,
                words.leave,
                restore::BUTTON_FONT_LOGICAL_PX * scale,
            ),
        };
        Some(restore::quit_layout(&content, width, height, scale))
    }

    /// **Which tree row the pointer is on, on whichever host owns it** (P150).
    ///
    /// The floats first and topmost first, then the docked columns, which is the
    /// order every other pointer question in this window is asked in: a window
    /// is drawn over the panes, so a point inside a floating tree standing
    /// across a column belongs to the window. That order is
    /// [`Self::pointer_target_at`]'s since the report of 2026-09-12 and no
    /// longer this function's own — which is what makes the *other* half of it
    /// true here too: a point inside a float that is not one of its rows is no
    /// row at all, rather than the row the window is covering.
    ///
    /// [`Self::file_row_under`] answers the *context menu's* question, which is
    /// a different question and not a narrower one: it wants a whole
    /// [`crate::FileMenuTarget`] — a path, a door and which verbs the row has — and it
    /// declines the two kinds of row that lead nowhere. This one answers "which
    /// row", because the glance card has its own rules about which kinds of row
    /// it will show and the drag has different ones again.
    fn row_under(&mut self, position: PhysicalPosition<f64>) -> Option<(RowHost, usize)> {
        match self.pointer_target_at(position) {
            Some(PointerTarget::Float(id, float::FloatPart::Row(index))) => {
                Some((RowHost::Float(id), index))
            }
            // **And every other part of that window is no row at all** (user
            // report 2026-09-12). A float is opaque to the hover exactly as it
            // is to the press: a hand resting on a preview window's text is not
            // resting on the docked row behind it, so nothing lights and the
            // glance clock arms nothing — and a card already up is retired by
            // this `None`, which is what `observe_file_peek` is told when the
            // hand leaves a row.
            Some(PointerTarget::Float(..)) => None,
            // **And a strip is no row either** (T-STRIP-HOVER-THROUGH,
            // 2026-10-04): it is drawn over whatever it covers, so a glance
            // cannot arm from under it.
            Some(PointerTarget::Notice(..) | PointerTarget::Search(_)) => None,
            Some(PointerTarget::Chrome(seats::ChromeTarget::FilesRow { seat, index })) => {
                Some((RowHost::Column(seat), index))
            }
            // **A column on its Git page answers the same question** (user
            // report, 2026-08-17). The verb inside a row counts as the row, the
            // way a tree row's triangle and its name do: a hand crossing from a
            // path to the `+` beside it has not left the row, and a glance that
            // reset there would be a glance that never matured.
            Some(PointerTarget::Chrome(
                seats::ChromeTarget::GitRow { seat, index }
                | seats::ChromeTarget::GitAct { seat, index, .. },
            )) => Some((RowHost::Git(seat), index)),
            // **And last, the output itself** (user ruling 2026-08-27, §7.29).
            // Last because the chrome is drawn over the panes and a point inside
            // a tree standing across a terminal belongs to the tree, which is
            // the order the floats above already establish; a cell is what is
            // left when nothing on the glass has claimed the point.
            _ => self.terminal_reference_cell(),
        }
    }

    /// **Put the target of a link this window has met in front of that pane's worker**
    /// (audit 3 C-2) — the question whose answer [`Self::seat_path_verdict`] reads.
    ///
    /// **The one function every gesture asks through** (closure review B-1). It was called from
    /// `pointer_moved` alone, which is `CursorMoved` and nothing else — so a link that arrived
    /// under a *resting* pointer, by a wheel scroll or by a program printing a fresh line, was
    /// never asked about, and the click on it answered nothing. Clicking again changed nothing
    /// either, because only motion put the question. A gesture that can meet a reference asks the
    /// same thing a pointer move asks, through here, so the four doors cannot drift:
    /// the pointer move, the press going down, the hand-over modifier going down, and the frame
    /// that redraws under a pointer standing still.
    ///
    /// The lexical gate is asked here and not on the worker for the reason it has always been
    /// asked first: it costs nothing, and a device path, a verbatim path or a stranger's
    /// distribution share is refused without anybody being queued for it. Everything past it is
    /// the worker's, including the two questions that used to be this thread's — whose machine the
    /// volume is, and what the reparse points on the way in lead to.
    ///
    /// Idempotent and cheap: an answered name, a queued one and one a worker is holding all cost a
    /// map lookup ([`bt_term::DualPlaneSession::ask_about_link_target`]), which is what lets every
    /// door call it unconditionally.
    fn ask_the_worker_about_a_link_target(&mut self, seat: SeatId, uri: &str) {
        let namespace = self.seat_path_namespace(seat);
        let Some(path) =
            link_target_to_ask_about(uri, bt_transcript::paths::PathNamer::Pane(&namespace))
        else {
            return;
        };
        if let Some(TerminalPane { session: leaf, .. }) = self.sessions.get_mut(&seat) {
            leaf.model_ask_about_link_target(path);
        }
    }

    /// **Who owns the glass under this pointer**, as the window manager sees it
    /// — all three answers, because this window's two readers want opposite
    /// things from the third.
    ///
    /// The one door onto the question, so that the release asks the very thing
    /// [`Self::drive_drag`] asks before it surveys, with the same conversion
    /// into screen pixels, and only the *default* differs between them.
    ///
    /// **[`GlassHere::Unknown`] is a real answer and not a failure.** It is what
    /// a point no window covers gives on Windows, and — the case that matters —
    /// what a window belonging to **another application** gives on macOS, where
    /// `windowWithWindowNumber` only knows this process's own windows. So a
    /// covered pane answers `Theirs` on one platform and `Unknown` on the other,
    /// and a rule that treated the two differently would be right on one system
    /// only.
    pub(crate) fn glass_here(&self, position: PhysicalPosition<f64>) -> GlassHere {
        let Some((x, y)) = self.to_screen(position) else {
            return GlassHere::Unknown;
        };
        self.window
            .window
            .glass_at(x.round() as i32, y.round() as i32)
    }

    /// **Open the broker for a payload that is allowed to leave this window**
    /// (multiwindow slice F2).
    ///
    /// **All three payloads may, since 2026-08-30.** A row used to be turned away
    /// here with a standing note — *a row travels as a path, and there is no verb
    /// in this program for a path let go over another window*. §7.1.1's two
    /// tab-strip verbs are that verb, and they are the same two on any window's
    /// tab list: the ruling's own reason is that a file is a **path**, so nothing
    /// has to be carried across a boundary for the other window to open it. That
    /// is why this is one line deleted rather than a second broker — the cargo,
    /// the label, the spring and the deadline are the ones a pane already uses.
    ///
    /// F5's two numbers are read here and never again: the grip is where the hand
    /// closed on the window, and where the hand closed does not move because the
    /// tab list scrolled underneath it.
    fn open_broker(&mut self, source: &DragSource, position: PhysicalPosition<f64>) {
        let scale = self.window.renderer.scale_factor().max(0.01);
        let size = self.window.window.inner_size();
        let window = self.window_id();
        self.app.drag_broker = Some(DragBroker {
            source: window,
            cargo: source.clone(),
            face: None,
            cargo_tree: None,
            cargo_pane: None,
            guest_mini: None,
            pointer: self.to_screen(position).unwrap_or((position.x, position.y)),
            grip: TearGrip {
                grab_logical: ((position.x / scale) as f32, (position.y / scale) as f32),
                size_logical: (
                    (f64::from(size.width) / scale) as f32,
                    (f64::from(size.height) / scale) as f32,
                ),
            },
            aim: BrokerAim::Home,
            spring: SpringGate::default(),
            guard: DragGuard::sample(),
        });
    }

    /// **Put the keyboard in one named pane of the active tab**, however it was
    /// named.
    ///
    /// [`Runtime::focus_pane_at`] without the pointer: the press resolves a
    /// position to a seat and then does exactly this, and the attention queue's
    /// jump names its seat outright. Two doors, one room — a second spelling of
    /// "focus this pane" is a second place for the frame slot to be forgotten.
    /// **The keyboard door, so a formula's hover ends here too** (audit
    /// 2026-09-15, RB-3).
    ///
    /// Here and deliberately **not** in [`Self::settle_focus_on`], which the two
    /// doors share. The other one is [`Self::focus_pane_at`], and that is a
    /// *press*: the press that focuses an unfocused pane is very often the press
    /// that operates the mark in it, and a clear on that road would take the
    /// marks off the glass — and the shell's own `toolbar_visible` with them —
    /// between the pointer landing and `math_hit` being asked. This door is the
    /// one nothing about the pointer reaches: a pane chord, or the attention
    /// queue jumping to a seat.
    pub(crate) fn focus_seat(&mut self, seat: SeatId) -> Result<()> {
        self.leave_hovered_math(Instant::now(), MathHoverExit::BandLeftTheScreen)?;
        self.take_keyboard_into(seat)?;
        self.settle_focus_on(seat)
    }

    /// **A path that landed in a terminal takes the keyboard with it**
    /// (owner's ruling 2026-09-17, `T-FOCUS-FOLLOWS-DROPPED-PATH`).
    ///
    /// The ruling's own reason, met on the machine: what a reader types after
    /// dropping a file is `Enter`, or the rest of the argument. With the
    /// keyboard left where it was, that keystroke goes into a different shell —
    /// which is the wrong-pane hazard the drop's three review rounds closed for
    /// the path, reopened for the key after it.
    ///
    /// **[`Self::focus_seat`] with one line in front of it**, and the line is
    /// [`Self::insert_path_into_terminal`]'s own (K144): the column very likely
    /// holds the keyboard, because the press that picked the row up is
    /// [`Self::focus_pane_at`]'s files arm, and a path that arrives in a shell
    /// the arrow keys do not reach is a path you cannot edit. The external drop
    /// road takes the same line for the same reason — the column may have been
    /// clicked at any point before the hand went to another application.
    ///
    /// [`FilesFocusArrival::Pointer`] because a drop is a pointer gesture: it
    /// said where it was going, so nothing is lit.
    ///
    /// **Called only after bytes have actually been written**, never on a
    /// refusal. See [`Self::paste_paths_into`], which answers that question, and
    /// [`Self::paste_offer_kept`], which is not consulted here at all — where
    /// the bytes go is settled before this runs and this cannot reach it.
    pub(crate) fn focus_the_pane_a_path_landed_in(&mut self, seat: SeatId) -> Result<()> {
        // **Every surface that could be holding the keyboard instead has to
        // give it up, not just the column** (review 2026-09-17 P1-a). Moving
        // the tree's focus resolves exactly one of the four rungs
        // ([`Self::keyboard_owner`]) — the *focused preview seat*, which stops
        // being a preview the moment a terminal is focused. The other three
        // survive it, and each is a measured way for the next `Enter` to go
        // somewhere other than the shell the path just landed in:
        //
        // * a **torn-off preview float** the reader clicked into, which
        //   `focused_preview_float` goes on finding;
        // * a **live preview editor**, which `preview_edit_focus` goes on
        //   naming even after the pane behind it loses the layout's focus;
        // * the **search capsule's field**, which owns the keys while the caret
        //   is in it.
        //
        // Each is released through the door the pointer road already uses —
        // `float.blur()` from [`Self::focus_pane_at`], `leave_preview_page` from
        // the click-away roads, `search.blur()` from the button router — because
        // a second spelling of "give the keyboard back" is a second place for
        // one of these to be forgotten, which is how this one was missed.
        //
        // The modal owners are **not** on this list and must never be: a quit
        // card, a settings page, a gate, a menu, the palette and the rename box
        // are answered rather than dismissed, and a drop does not reach this
        // function while one of them is up — [`Self::a_modal_holds_the_window`]
        // refuses the whole gesture before anything is written.
        if self.set_files_keyboard(None, FilesFocusArrival::Pointer) {
            self.refresh_chrome();
        }
        if let Some(surface) = self.preview_edit_focus() {
            self.leave_preview_page(surface);
        }
        if self.window.search.is_focused() {
            self.window.search.blur();
            self.after_search_change()?;
        }
        if let Some(hold) = self.window.question_field.as_mut() {
            hold.holds_keyboard = false;
        }
        if self.window.float.blur() && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        self.focus_seat(seat)
    }

    /// The layout half: the tree's own focus, and everything that hangs off it.
    pub(crate) fn settle_focus_on(&mut self, seat: SeatId) -> Result<()> {
        if !self.seats.set_focus(seat) {
            return Ok(());
        }
        // Focus is W2's input, so the window's own minimum can move with it —
        // the focus seat is the last one the concession ladder folds.
        self.apply_window_min_inner_size()?;
        self.commit_seat_geometry()?;
        self.mark_session_dirty(Instant::now());
        Ok(())
    }

    pub(crate) fn send_user_input(
        &mut self,
        bytes: &[u8],
        context: &'static str,
        kind: UserInputKind,
    ) -> Result<()> {
        let view_changed = kind.returns_view_to_live() && self.return_to_live_for_input();
        // Typing into the stand-in shell is what makes it yours. From here on a
        // Restore appends beside it instead of clearing it away underneath you.
        if self.window.placeholder_tab == Some(self.window.tabs[self.window.active_tab].id) {
            self.window.placeholder_tab = None;
        }
        self.pending_keyboard_at = Some(Instant::now());
        // No shell, nowhere for the bytes to go (§7.1.6h). Reached only if a
        // keystroke got past `keyboard_owner_is_a_shell`, which a folder tab
        // already answers `false` for — so this is the belt on a gesture that
        // has no business arriving, written as a `flatten` rather than an
        // `expect` because "nothing was typed into" is a real outcome and a
        // panic is not.
        if let Some(leaf) = self.focused() {
            leaf.write_person_input(bytes, context)?;
        }
        if view_changed {
            self.publish_frame(FrameTrigger {
                occurred_at: self.pending_keyboard_at.unwrap_or_else(Instant::now),
                source: FrameSource::Keyboard,
            })?;
        }
        Ok(())
    }
}

/// The cursor a hosted page asked for, in winit's vocabulary.
///
/// The numbers are Win32 `IDC_*` values, which is what `CursorChanged` reports
/// and the only form the engine offers. The five below are the five gate 3
/// measured a page asking for; anything else falls back to nothing — **not** to
/// an arrow, because "the page said something this window cannot draw" and "the
/// page asked for the default" are different, and only the second of them means
/// the arrow.
pub(crate) fn web_page_cursor(system_cursor_id: u32) -> Option<winit::window::CursorIcon> {
    use winit::window::CursorIcon;
    Some(match system_cursor_id {
        32512 => CursorIcon::Default,
        32513 => CursorIcon::Text,
        32649 => CursorIcon::Pointer,
        32514 => CursorIcon::Wait,
        32515 => CursorIcon::Crosshair,
        32642 => CursorIcon::NwseResize,
        32643 => CursorIcon::NeswResize,
        32644 => CursorIcon::EwResize,
        32645 => CursorIcon::NsResize,
        32646 => CursorIcon::Move,
        32648 => CursorIcon::NotAllowed,
        _ => return None,
    })
}

/// **Where a button event is answered from** (user report, 2026-09-10).
///
/// `live` is [`crate::WindowRuntime::pointer_position`] — where the hand *is* — and it
/// is `None` the moment winit says `CursorLeft`. `last_seen` is
/// [`crate::WindowRuntime::pointer_last_seen`], the same value kept after the hand has
/// gone.
///
/// **A button coming up is answered from the remembered place when the live one
/// has gone; a button going down is not.** Every gesture this window holds is
/// ended inside `chrome_mouse_input`, and every one of them is held on purpose
/// while the hand works *outside* its own box — a picture panned past its pane,
/// a divider dragged past the window's edge, a selection drawn off the end of a
/// document. A release that cannot reach that router ends nothing, so the hand
/// stays closed and the next gesture starts from the one that never finished. A
/// press has no such thing to finish, and a window the pointer has left has no
/// honest answer to "what is under it", so a press asks only the live pointer.
pub(crate) fn button_router_position(
    state: ElementState,
    live: Option<PhysicalPosition<f64>>,
    last_seen: Option<PhysicalPosition<f64>>,
) -> Option<PhysicalPosition<f64>> {
    match state {
        ElementState::Released => live.or(last_seen),
        ElementState::Pressed => live,
    }
}

/// The **grid** cell a drawn cell stands on, for the protocol to report to the child.
///
/// Both numbers come out of `ViewportFrame::live_point_at`, which is the one place the two axes are
/// converted and the only place that knows where this pane's horizontal window sits
/// (`docs/plans/horizontal-scroll/plan.md` §5.5). Reporting `hit.column` unchanged — which is what
/// this did until the axis existed — would tell a mouse-tracking program the column the pointer was
/// *painted* in, and every program that draws by coordinate would answer somewhere else.
pub(crate) fn live_viewport_mouse_hit(
    frame: &ViewportFrame,
    hit: bt_render::GridHit,
) -> bt_render::GridHit {
    // The mapping belongs to the actual presented frame. Frozen/staging pixels above the
    // mutable viewport retain Windows Terminal's clamp-to-live-row-zero behaviour, and a pointer
    // past the grid's last column clamps to it exactly as one past the right-hand edge always has.
    let point = frame.live_point_at(hit.row, hit.column);
    bt_render::GridHit {
        row: point.map_or(0, |point| point.row),
        column: point.map_or_else(
            || {
                frame
                    .horizontal
                    .to_content(bt_viewport::horizontal::ViewportColumn(hit.column))
                    .0
                    .min(frame.columns.get().saturating_sub(1))
            },
            |point| point.column,
        ),
    }
}

/// Whether a press in a mouse-tracking pane is the window's rather than the
/// program's (user ruling, 2026-08-16 — ticket #59; gate ③ repealed by the user
/// on 2026-08-20, see §7.1.5f).
///
/// **The underline is a promise.** Claude Code turns on 1000/1002/1003/1006 and
/// then keeps printing paths and links; a file path it printed wears our solid
/// underline the moment the pointer crosses it, hover-peeks a picture, and —
/// until this ruling — swallowed the click that underline just promised, because
/// the pane reported tracking and every left press went to the child. A mark that
/// answers a hover and not a click is the window lying about what it can do, so
/// the mark decides: where there is a verified target of ours, the press and its
/// release are ours; everywhere else the program keeps the whole mouse.
///
/// **Two guards, and each of them is the ruling's own wording.**
///
/// * *A verified target of ours.* Not "the text looks like a path" — the same
///   `verified` bit the underline is painted from, so the promise and the verb
///   are one fact rather than two agreeing lists.
/// * *Left only.* Right and middle carry no local verb, so taking them would be
///   a hole in the program's mouse bought for nothing.
///
/// **Which screen is up is not one of them, and the screen is not a parameter.**
/// The 2026-08-16 ruling had a third guard, *primary screen only*, resting on
/// the fact that nothing scanned an alternate screen and so there was no promise
/// there to keep. It wrote itself down rather than falling out of that absence
/// precisely because "there is nothing there" is not a decision and the slice
/// that taught the scanner about alt screens would repeal it silently. That
/// slice arrived: OSC 8 spans and bare URLs are found on the alternate screen
/// and underlined there, Claude Code prints them there, and the user repealed
/// gate ③ on 2026-08-20 on the ruling's own argument. The price is written down
/// with it — a full-screen program never sees the press that landed on a link,
/// and `Shift` cannot hand that one back the other way.
///
/// Shift is untouched above all of this: it has always meant "this press is the
/// window's", and it still does on every cell and on both screens.
pub(crate) fn press_belongs_to_the_window(
    button: input::MouseProtocolButton,
    target: PressedCellTarget,
) -> bool {
    button == input::MouseProtocolButton::Left && target == PressedCellTarget::Ours
}

/// Whether a right press inside a pane raises this window's own menu, or belongs
/// to the program running in it (ticket #62, item 2).
///
/// **When nothing is tracking the mouse, a right press is ours.** That is the
/// ordinary case and the one the menu exists for: the pane is showing a shell's
/// output, nobody has asked for mouse reports, and right-click means what it
/// means everywhere else on the platform.
///
/// **When something *is* tracking, the press is the program's, and the menu
/// moves to `Shift`+right.** vim's own right-click menus, lazygit's panels and
/// mc's drag selection are verbs a program wrote and asked for, and a terminal
/// that swallowed them to show its own list would be a terminal you cannot run
/// those programs in. Windows Terminal and VS Code both settle it this way, and
/// `Shift` is already this window's word for "this press is mine" — it is the
/// same modifier that hands a selection drag back from a tracking program
/// ([`route_forwarded_mouse_button`]), so nothing new has to be learned.
///
/// **The alternate screen needs no line of its own here** — as, since the
/// 2026-08-20 repeal, it needs none in [`press_belongs_to_the_window`] either: a
/// full-screen program that wants the mouse turns tracking on, and one that has
/// not is a program with no use for a press this window could give it. The rule
/// is about who asked for the mouse, not about which screen is up.
///
/// This is deliberately the exact complement of the forward test above for the
/// right button, so the two can never both claim one press: `forward` is
/// `!shift && tracking`, and this is `!tracking || shift`.
pub(crate) fn right_press_raises_terminal_menu(
    modes: TerminalModes,
    modifiers: ModifiersState,
) -> bool {
    modes.mouse_tracking == MouseTracking::Off || modifiers.shift_key()
}

/// **One button event of a gesture handed to the program**, and what it does
/// to the route that holds the gesture.
///
/// **One gesture, one button** (T-STRIP-HOVER-THROUGH, final review
/// 2026-10-04). A press is forwarded only when no forwarded gesture is already
/// latched, and only the release of the button that latched it ends it. While
/// it is held, another button's press and release are not forwarded under it
/// and do not touch it: they go on down the window's ordinary road as events of
/// their own, where an overlay, a menu or the window's own surfaces can take
/// them — and a child holding the left button is never told the left button
/// came up because the right one did.
#[expect(
    clippy::too_many_arguments,
    reason = "one button event and the six facts it is judged on; the owner is the press's address"
)]
pub(crate) fn route_forwarded_mouse_button(
    route: &mut Option<MouseRoute>,
    state: ElementState,
    button: input::MouseProtocolButton,
    hit: bt_render::GridHit,
    modes: TerminalModes,
    modifiers: ModifiersState,
    target: PressedCellTarget,
    owner: PasteTarget,
) -> Option<Vec<u8>> {
    let forward = !modifiers.shift_key()
        && modes.mouse_tracking != MouseTracking::Off
        && !press_belongs_to_the_window(button, target);
    match state {
        ElementState::Pressed if forward && route.is_none() => {
            *route = Some(MouseRoute::Forward {
                button,
                sgr: modes.sgr_mouse,
                owner,
            });
            Some(input::mouse_bytes(
                modes.sgr_mouse,
                button,
                input::MouseProtocolEvent::Press,
                hit.row,
                hit.column,
                modifiers,
            ))
        }
        // The release is owed to the press that was forwarded, so it is spelled
        // the way that press was spelled: the latch carries the encoding, and the
        // modes are not asked again. A prompt landing between the two halves of a
        // click retires `1006` (§7.1.5i); reading it here would split one click
        // across two protocols.
        ElementState::Released => {
            let Some(MouseRoute::Forward {
                sgr,
                button: latched,
                ..
            }) = route
            else {
                return None;
            };
            if *latched != button {
                return None;
            }
            let sgr = *sgr;
            *route = None;
            Some(input::mouse_bytes(
                sgr,
                button,
                input::MouseProtocolEvent::Release,
                hit.row,
                hit.column,
                modifiers,
            ))
        }
        _ => None,
    }
}

/// The encoding and the button a pointer move is reported in, or `None` when
/// this move is not the program's to hear.
///
/// **A move made with a button down is part of that button's gesture, so it is
/// spelled the way that button's press was spelled** (DESIGN §7.1.5i) — the
/// same latch the release arm of [`route_forwarded_mouse_button`] answers from,
/// for the same reason. `\e[?1006l` is a mode of its own: a program can drop the
/// encoding while keeping its tracking level, and motion that re-read
/// `modes.sgr_mouse` would hand the child an SGR press, a run of X10 moves and
/// an SGR release — one drag in two protocols, with the moves the half it cannot
/// pair to the button it is holding. The prompt-start retirement is the case
/// this used to be argued from and the only one it covered: it takes tracking
/// with it, so the guard below returns before any encoding question is asked.
///
/// **With no press in flight the modes are read as they are**, because there is
/// no press to owe anything to — a mode change is a fact about the next gesture,
/// and the press that begins it latches whatever the modes say then.
pub(crate) fn route_forwarded_mouse_motion(
    route: Option<&MouseRoute>,
    modes: TerminalModes,
    modifiers: ModifiersState,
) -> Option<(bool, input::MouseProtocolButton)> {
    if modifiers.shift_key() || modes.mouse_tracking == MouseTracking::Off {
        return None;
    }
    match route {
        Some(MouseRoute::Forward { button, sgr, .. })
            if modes.mouse_tracking != MouseTracking::Click =>
        {
            Some((*sgr, *button))
        }
        None if modes.mouse_tracking == MouseTracking::Motion => {
            Some((modes.sgr_mouse, input::MouseProtocolButton::None))
        }
        _ => None,
    }
}

/// Whether a press that hit no chrome target reaches no terminal grid, and so is
/// the seat's to keep rather than the selection machinery's to act on.
///
/// A press belongs to **the seat it lands in**. It reaches a grid exactly when
/// that seat is a terminal leaf this tab holds a shell for — `seat_holds_a_shell`
/// asks the same `sessions` map [`Runtime::pane_hit_context`] reads, so the press
/// and the hover agree about what is a terminal by construction. A files column,
/// a preview body and a placeholder are all seats without shells, and the surface
/// between panes is no seat at all; none of them has cells for a press to select.
///
/// This used to ask [`seats::terminal_contains`] of `seats.identity()` — the tab's
/// *primary* seat, a stored field naming one fixed leaf that moves only when the
/// leaf it names is closed, and never with focus. In a lone-terminal tab that is
/// the pane you are pressing in and the mistake was invisible. Split the tab and
/// every press outside the primary pane answered "consumed by chrome", so
/// `mouse_input` returned before [`Runtime::begin_local_selection`] and only one
/// pane in the whole window could be dragged over. The pane still *looked* alive
/// under the press, because D40's `focus_pane_at` runs above this router and had
/// already moved the focus there — which is precisely why the symptom read as
/// "selection is broken in this pane" rather than "the press never arrived".
pub(crate) fn press_reaches_no_grid(
    layout: &SeatLayout,
    x: f64,
    y: f64,
    seat_holds_a_shell: impl Fn(SeatId) -> bool,
) -> bool {
    match seats::pane_at(layout, x, y) {
        Some(seat) => !seat_holds_a_shell(seat),
        None => true,
    }
}

/// **The identity a pressed target names**, resolved against the very rows the
/// press was measured against.
///
/// A files row is the one chrome target keyed by a *position in a list*, and the
/// list is the one thing closing a name editor changes: the pending row is in it
/// while the box is open and gone the moment the box closes. So this is where an
/// index stops being the answer and the row's stable key starts.
pub(crate) fn pressed_row_identity(
    target: Option<seats::ChromeTarget>,
    measured: &BTreeMap<SeatId, seats::FilesTreeContent>,
) -> Option<(SeatId, String)> {
    let seats::ChromeTarget::FilesRow { seat, index } = target? else {
        return None;
    };
    let row = measured.get(&seat)?.rows.get(index)?;
    Some((seat, row.key.clone()))
}

/// Where that identity is in the rebuilt list — or that it is not in it.
///
/// The index is re-derived and the choice is not, which is the whole of the
/// rule: a row that moved up because the box above it closed is still the row
/// the reader pressed, and a row that *was* the box is a row nobody pressed
/// twice.
pub(crate) fn press_after_blur(
    pressed: Option<(SeatId, String)>,
    rebuilt: &BTreeMap<SeatId, seats::FilesTreeContent>,
) -> PressAfterBlur {
    let Some((seat, key)) = pressed else {
        return PressAfterBlur::AskAgain;
    };
    rebuilt
        .get(&seat)
        .and_then(|tree| tree.rows.iter().position(|row| row.key == key))
        .map_or(PressAfterBlur::Gone, |index| {
            PressAfterBlur::Row(seat, index)
        })
}

/// **Which axis the platform put this report on**, which is a fact about the
/// report and not about whatever surface it lands on.
///
/// A tilt wheel and a touchpad's second finger arrive as a number on `x`. There
/// is no modifier to read and no phase to read — the component has travelled
/// this window's whole wheel path since the window was written and been dropped
/// at the far end by every consumer that only ever looked at `y`.
///
/// **The larger component is the gesture and the smaller one is the hand not
/// being straight.** That sentence was already written down inside
/// [`Runtime::wheel_columns`], where it governed the pixel arm alone; a
/// [`WheelBurst`] merges consecutive reports, so a run that is mostly down and a
/// little sideways reaches a consumer as *one* `LineDelta` carrying both, and the
/// line arm needs the same rule. Ties go to the vertical: it is the axis every
/// surface in this window has, and a hand that is not tilting means it.
///
/// One function, so the terminal and the preview cannot come to different
/// conclusions about the same report.
pub(crate) fn wheel_points_sideways(delta: MouseScrollDelta) -> bool {
    let (x, y) = match delta {
        MouseScrollDelta::LineDelta(x, y) => (x, y),
        MouseScrollDelta::PixelDelta(position) => (position.x as f32, position.y as f32),
    };
    x != 0.0 && x.abs() > y.abs()
}

/// **`Shift`+wheel arrives lying on its side on macOS, and this is where it is
/// stood back up** (owner report, Mac mini, 0.4.1).
///
/// A formula had pushed twenty-one rows above the pane of an alternate-screen
/// program, the chip said `21 rows above · Shift+wheel`, and the gesture the
/// chip names did nothing at all. Nothing in this window was wrong about it:
/// [`wheel_route`] read the `Shift` and ruled [`WheelRoute::Local`] exactly as it
/// does on Windows. What was wrong was the number. **macOS rewrites `Shift` plus
/// a vertical wheel into a horizontal scroll event before any application sees
/// it** — AppKit swaps the axes, so `scrollingDeltaX` carries the turn and
/// `scrollingDeltaY` is zero — and winit's macOS backend passes both components
/// through as they stand (`platform_impl/macos/view.rs`, `scrollWheel:`). A local
/// row scroll asked that report how far down to go, read `y`, and got zero.
///
/// **The sign is a copy and not a negation.** winit's own contract is that a
/// positive component means "the content should move right and down", i.e. reveal
/// what is left and above, on *both* axes — so "back" is positive either way and
/// the swap AppKit performs is sign-preserving. A turn away from the hand that
/// would have been `LineDelta(0, 3)` on Windows reaches us as `LineDelta(3, 0)`
/// on a Mac, and putting the `3` back on `y` makes the two platforms deliver the
/// same queued report for the same hand movement — which is the property the
/// tests pin, and which also fixes the direction of `Shift`+wheel over a long
/// line on a Mac, where `wheel_columns` was taking a sideways `x` as it stood
/// while Windows was negating a `y`.
///
/// **It is macOS's rewrite, so it is asked of macOS and of nowhere else**
/// (0.4.2 release review, X-5). The first landing applied the rule on every
/// platform, on the reasoning that a genuine sideways gesture comes without
/// `Shift` — and that is a guess about how a hand is held, not a fact about a
/// desktop. **A tilt wheel and a trackpad's second finger exist on Windows and
/// on Linux too**, and there a hand holding `Shift` over one of them is making a
/// sideways gesture and means it: nothing rewrote it on the way in, and turning
/// it into a vertical one would move the document under a reader who asked for
/// the line. So the third fact is the platform, and only the desktop that
/// actually performs the swap is allowed to have it undone.
///
/// `platform_swaps_shift_wheel` is that fact as a **value**, which is §4.3's
/// rule for every platform decision in this window (`crumb_segments_on`,
/// `input::effective_modifiers`): a `cfg!` asked inside the function would make
/// the rule unreadable — and untestable — from any machine but the one it is
/// about, and the interesting half of this rule is what it does *not* do
/// elsewhere. The call site asks `bt_platform::host_platform()`, which is where
/// this process reads a `cfg` once.
///
/// Applied where the platform's report becomes this window's — before
/// [`WheelBurst`] merges anything — so that every station downstream of the queue
/// reads one upright currency and none of them has to know which desktop it is
/// running on.
pub(crate) fn upright_wheel(
    delta: MouseScrollDelta,
    shift: bool,
    platform_swaps_shift_wheel: bool,
) -> MouseScrollDelta {
    if !shift || !platform_swaps_shift_wheel {
        return delta;
    }
    match delta {
        MouseScrollDelta::LineDelta(x, y) if y == 0.0 && x != 0.0 => {
            MouseScrollDelta::LineDelta(0.0, x)
        }
        MouseScrollDelta::PixelDelta(at) if at.y == 0.0 && at.x != 0.0 => {
            MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, at.x))
        }
        upright => upright,
    }
}

/// **One answer per subject, for however many readers ask** — the memo behind
/// [`Runtime::pointer_reference_at`] (audit 3 C-2).
///
/// A free function over the cell it is holding, so the property that matters can be stated as a
/// value: three questions about one subject run `resolve` **once**, and a question about another
/// subject runs it again. A memo that answered the second from the first would be the defect this
/// one repairs, upside down.
pub(crate) fn answered_once<Subject: Eq + Copy, Answer: Clone>(
    memo: &RefCell<Option<(Subject, Answer)>>,
    subject: Subject,
    resolve: impl FnOnce() -> Answer,
) -> Answer {
    if let Some((held, answer)) = memo.borrow().as_ref()
        && *held == subject
    {
        return answer.clone();
    }
    let answer = resolve();
    *memo.borrow_mut() = Some((subject, answer.clone()));
    answer
}

/// **The name a gesture puts in front of a pane's worker for a link target** — or nothing, which
/// is the answer for everything this window may not read unasked (audit 3 C-2; ticket 14).
///
/// The one lexical gate every door that asks goes through — the pointer move, the press, the
/// modifier going down and the frame under a still pointer — so that "a share is never asked
/// about" is one function's answer and not four callers' agreement. It costs no syscall: a
/// `file:` URI decoded, and [`bt_transcript::paths::may_read_unasked`] asked of the spelling.
/// Since `Ctrl` hands a share over (owner ruling 2026-09-21), this is the sentence that keeps the
/// other half of that ruling true: 「悬停不碰 UNC」.
pub(crate) fn link_target_to_ask_about(
    uri: &str,
    namer: bt_transcript::paths::PathNamer<'_>,
) -> Option<PathBuf> {
    let path = bt_platform::file_uri_to_path(uri)?;
    bt_transcript::paths::may_read_unasked(&path, namer).then_some(path)
}

/// Where a float actually stands this frame — its box displaced by however much
/// of `flyIn`'s `translateY(-5px)` it has left to travel.
///
/// One displacement of one frame rather than of each box inside it, which is how
/// a rising window stays internally consistent by construction. It is a free
/// function because the hit test and the paint must agree on it exactly: a window
/// hit-tested where it will be and drawn where it is would swallow clicks along a
/// five-pixel seam for the whole of its entrance.
/// Which dimension set this window is held to, chosen by **who is inside it**.
///
/// A free function beside [`risen_frame`] rather than a method, for the same
/// reason [`float::FloatSizing`] is a struct: "which tenant is this" is one
/// question with one answer, and the placement, the grip and the re-clamp all
/// have to be reading the same one.
fn float_sizing_of(win: &float::FloatWin) -> float::FloatSizing {
    if win.preview().is_some() {
        float::FloatSizing::preview()
    } else {
        float::FloatSizing::files()
    }
}

/// `pinned` gates **the grip and nothing else**, and it is a fact about the
/// window under the pointer rather than about the window at large — with several
/// floats on screen (2026-08-12) a peek standing over a pinned one would
/// otherwise wear its neighbour's shape. A peek is drawn without a grip, so the
/// gate is belt and braces there; a *pinned* window with no grip cannot exist,
/// so it is the only thing the flag has left to say.
///
/// **改判 2026-08-27 — a head is a handle whether or not the window is kept**
/// (user ruling; §7.29). This used to begin `if !pinned { return None }`, on the
/// reading that a peek's header is not a handle: *"A peek is not a window you
/// were told you had: its header is not a handle"*. That was true for exactly
/// as long as it was — 2026-08-12 gave the peek's header the six pixels that
/// keep it, and from that day the shape and the gesture disagreed: the one
/// header in the product that turns a passing glimpse into a window you own was
/// also the one header that advertised nothing at all. A gesture nobody can see
/// is a gesture nobody uses, which is the whole of what §7.21 was written about.
/// So the hand is offered wherever the carry can begin, and the sentence that
/// used to stand here is kept above as the record of the day it stopped being
/// true.
pub(crate) fn float_grasp(
    drag: Option<FloatDragKind>,
    hover: Option<float::FloatPart>,
    pinned: bool,
) -> Option<FloatGrasp> {
    if let Some(drag) = drag {
        return Some(match drag {
            FloatDragKind::Resize => FloatGrasp::Grip,
            FloatDragKind::Move { .. } => FloatGrasp::Carrying,
        });
    }
    match hover {
        Some(float::FloatPart::Grip) if pinned => Some(FloatGrasp::Grip),
        Some(float::FloatPart::Head) => Some(FloatGrasp::Head),
        _ => None,
    }
}

/// The shape the pointer wears — K113 included.
///
/// "You grabbed this with the pointing finger, and the cursor changing shape
/// mid-drag would say something happened when nothing did" (mock-up 1710-1711).
/// The mock-up pins the shape to `pointer` because in a browser an un-pinned
/// cursor flickers through three shapes on the way to the drop; here the shape a
/// tab press starts with is the ordinary arrow, so pinning it means keeping
/// *that* — the point is that it does not change, not which one it is.
///
/// The float is asked before the divider for the reason it is a separate gesture
/// at all: it is a *window over* the layout, so what it covers is not being
/// aimed at — the same order `cursor_moved` already gives the two drags.
pub(crate) fn pointer_cursor(
    dragging_tab: bool,
    float: Option<FloatGrasp>,
    divider_axis: Option<bt_layout::Axis>,
    over_link: bool,
    over_command_tick: bool,
    image: Option<ImageGrasp>,
) -> winit::window::CursorIcon {
    use winit::window::CursorIcon;
    if dragging_tab {
        return CursorIcon::Default;
    }
    // A picture larger than the body it is seen through can be carried, and the
    // hand says so with the same two shapes the float's header already uses
    // (ticket #60). Under the float's grasps for the link's reason below, and
    // above the link because a body showing a picture has no prose to hold one.
    if float.is_none()
        && let Some(grasp) = image
    {
        return match grasp {
            ImageGrasp::Open => CursorIcon::Grab,
            ImageGrasp::Closed => CursorIcon::Grabbing,
        };
    }
    // A markdown link is the one thing in the preview's body that answers a
    // press, and the pointing finger is how every reader on the desk says so.
    // Under the float's grasps, because a window standing over the document
    // covers what the pointer would otherwise be aiming at.
    if float.is_none() && over_link {
        return CursorIcon::Pointer;
    }
    // `.cmdtick { cursor: pointer }` — a tick answers a press, and the same
    // finger says so. Beside the link and under the float for the link's reason:
    // a window standing over a pane covers the rail on its edge.
    if float.is_none() && over_command_tick {
        return CursorIcon::Pointer;
    }
    match float {
        Some(FloatGrasp::Grip) => return CursorIcon::NwseResize,
        Some(FloatGrasp::Head) => return CursorIcon::Grab,
        Some(FloatGrasp::Carrying) => return CursorIcon::Grabbing,
        None => {}
    }
    match divider_axis {
        Some(bt_layout::Axis::Row) => CursorIcon::EwResize,
        Some(bt_layout::Axis::Col) => CursorIcon::NsResize,
        None => CursorIcon::Default,
    }
}

/// **A drag that moves panes goes on unless the glass is certainly somebody
/// else's** (multiwindow F2).
///
/// The unknown answer stays home, and that is the conservative direction here:
/// the cost of being wrong is that a pane lands in the window holding the
/// gesture instead of the one under the hand, which the reader can see happen
/// and undo by dragging it again.
pub(crate) const fn glass_allows_a_drop(glass: GlassHere) -> bool {
    !matches!(glass, GlassHere::Theirs)
}

/// The leaf a row payload arrives as when it splits a pane open.
///
/// The identity is a placeholder and deliberately so: [`seats::Seats::plan_drop`]
/// renumbers every arriving seat out of its own counters and reports the pairs
/// in [`seats::DropPlan::arrived`], which is where the commit reads the id that
/// actually landed. Minting a "real" id here would be spending a name the plan
/// may never adopt — a drag surveys on every pointer move.
///
/// No `fixed_extent` on the folder's seat: a column arriving fresh has no width
/// to bring, and F75's rule is that the kind's opening width applies. It is
/// [`seats::Seats::add_files_pane`]'s `None` arm, said the same way.
/// **P86 — is the hand back where it started?**
///
/// A free function for [`landing_for_aim`]'s reason: it is the sentence "this is
/// a retraction", and separating it from "what is under the pointer" is what
/// lets each be tested against its own inputs. Inclusive on all four edges,
/// because the ground a thing was picked up from includes its own border — a
/// gesture that ended one pixel inside the row it began in is the same gesture
/// that ended in the middle of it.
pub(crate) fn over_home_ground(home: Option<[f32; 4]>, position: PhysicalPosition<f64>) -> bool {
    home.is_some_and(|rect| {
        let (x, y) = (position.x as f32, position.y as f32);
        x >= rect[0] && x <= rect[2] && y >= rect[1] && y <= rect[3]
    })
}

/// J120, stated once.
///
/// **Ruling, recorded 2026-08-08.** The mock-up leaves a drag that landed
/// nowhere exactly where the live reorder last put it (`!d.target` falls into
/// the same arm as `d.target.reordered` and returns, 7202-7208). The native
/// build slides it home instead, and the argument is the mock-up's own: a
/// reorder performed on the way to a drop is part of that drop's gesture, so a
/// release that commits nothing must not keep half of what it did on the way.
///
/// It is deliberately **not** the same verdict as a cancel even though the two
/// share the motion. A cancel is the user retracting the gesture; this is the
/// gesture finishing and finding nowhere to be. Nothing downstream distinguishes
/// them *today* — both go home and neither writes the session — and that is a
/// fact about this slice rather than a claim about the ruling: the moment a
/// landing exists that a release can commit and an Esc must not, the two callers
/// are already separate.
/// What an aim means once you know what is in the hand — K135, stated once.
///
/// **Never onto yourself.** A pane held over its own rectangle has no landing in
/// any zone: `if (drag.kind === "pane" && drag.leafId === leafId) { hidePreview();
/// return; }` (7101). Splitting a pane against itself and swapping it with
/// itself are both the identity, and the honest report of a gesture that would
/// do nothing is that there is nothing there.
///
/// The rim is exempt and could not be otherwise. It docks against the *whole*
/// layout (G82/G83), so it has no target seat that could be yours — the pane in
/// your hand is part of the whole rather than the thing being aimed at, and
/// dragging your own pane out to the rim is exactly how you move it beside
/// everything else.
///
/// A free function rather than a method because it needs nothing from the
/// window: it is the sentence "who may land on what", and separating it from
/// "what is under the pointer" is what lets each be tested against its own
/// inputs.
/// The `showing` argument is what §7.1.6k added and it is K135 read exactly:
/// the identity being compared is a *pane*, and a pane is a tab and a seat. A
/// spring-loaded drag can put the pointer over another tab's layout while the
/// hand still holds a pane of the tab it set out from, and comparing seat
/// numbers alone would answer "that is the one in your hand" about a pane in
/// another room that merely shares its number.
pub(crate) fn landing_for_aim(
    source: &DragSource,
    showing: TabId,
    aim: seats::LayoutAim,
) -> Option<DropLanding> {
    let (target, landing) = match aim {
        seats::LayoutAim::Rim(edge) => return Some(DropLanding::RootRim { edge }),
        seats::LayoutAim::SeatEdge(target, edge) => {
            (target, DropLanding::SeatEdge { target, edge })
        }
        seats::LayoutAim::SeatCentre(target) => (target, DropLanding::SeatCentre { target }),
    };
    (source.pane_here(showing) != Some(target)).then_some(landing)
}

/// The mock-up's commit table (7202-7231), as one function.
///
/// **Four answers for five landings, and the grouping is the table's own.** A
/// strip reorder has already happened and is kept; the three landings inside the
/// layout are performed now against the tree the plan built; a tear-out is
/// performed now against the *strip*; an empty hand is the only "nowhere to be".
///
/// **[`DropLanding::StripExtract`] used to sit with `None`, and the whole of
/// U12 stage C is that it no longer does.** The argument for sending a tear-out
/// home was that a tab in this build was a tree plus exactly one shell —
/// `TabState` held one `PtySession`, [`seats::Seats`] named one `terminal` seat —
/// so a pane leaving one produced either a tab with no shell or a tab with two,
/// and I106 is the crash report for the first. Both halves of that argument are
/// now false. Phase A gave every Terminal leaf its own [`crate::ShellSession`], so the
/// tab a pane leaves keeps a shell per leaf that stayed and the tab it becomes
/// gets the one that travelled with it. Nothing is spawned and nothing is killed:
/// the ConPTY, the screen and the scrollback are the same objects on both sides
/// of the gesture, which is the only reading of "tear this pane out" that does
/// not lose the user's work.
///
/// What remains of the old caution is [`super::tabs::pane_can_become_a_tab`], one step
/// upstream: a files column or a preview still cannot be a strip entry, and
/// [`Runtime::survey_strip`] declines to offer the landing at all rather than
/// letting the release find that out. M147 rules a refusal must be visible, and a
/// strip preview has no dashed form to wear — so the honest way for the strip to
/// say "not this one" is the mock-up's own, which is to draw nothing (6789's
/// `paneCount > 1` guard is the same sentence about a different limit).
///
/// The verdict is still a fact about the landing rather than about which
/// landings are reachable, which is why it is decided here and not inside
/// [`Runtime::release_drag`]'s match.
pub(crate) fn release_verdict(landing: Option<DropLanding>) -> DragRelease {
    match landing {
        Some(DropLanding::StripReorder { .. }) => DragRelease::Commit,
        Some(
            DropLanding::RootRim { .. }
            | DropLanding::SeatEdge { .. }
            | DropLanding::SeatCentre { .. },
        ) => DragRelease::Land,
        Some(DropLanding::StripExtract { slot }) => DragRelease::Extract { slot },
        Some(DropLanding::StripAdopt { tab }) => DragRelease::Adopt { tab },
        None => DragRelease::Home,
    }
}

/// **Closed by its own trigger** (owner's report 2026-09-13) — the rule itself,
/// with no window around it.
///
/// `raised` is what the open popup hangs from and `pressed` is what the press
/// landed on. When they are the same control the press has already done its work
/// by putting the popup away, and it must go no further: letting it travel on is
/// the second handler that re-opens what the first one just shut.
///
/// **A popup with no trigger is never spent this way.** A context menu is raised
/// by a gesture and not by a button, so there is no press that can be "its own"
/// — every press outside it dismisses it and then goes on being the press it
/// was. That is the whole content of the `None` arm, and it is why the argument
/// is an `Option` rather than a caller-side `if`.
pub(crate) fn press_spends_itself_closing(
    raised: Option<OwnTrigger>,
    pressed: Option<PopoverTrigger>,
) -> OwnPress {
    let Some(raised) = raised else {
        return OwnPress::Elsewhere;
    };
    if Some(raised.control) != pressed {
        return OwnPress::Elsewhere;
    }
    if raised.keeps_the_press {
        OwnPress::Handed
    } else {
        OwnPress::Spent
    }
}

/// **A second press on a `⌄` pins a peek and closes only a pinned menu** (owner
/// ruling 2026-09-23: 「窥视中点按钮=钉住」「"再点即收"只在钉住态成立」) — the
/// rule, with no window around it.
///
/// `verdict` is [`press_spends_itself_closing`]'s answer and `gate` is the gate
/// of the menu that is up when a `⌄` governs it
/// ([`Runtime::chevron_menu_up`]). A press that would be spent closing its own
/// popover pins it instead when that popover is a peek; a press on a pinned
/// menu's button is spent closing it, as before; and every other verdict —
/// a press elsewhere, a trigger that keeps its press, a popover no `⌄` governs
/// — passes through untouched.
/// **Whether a right press lands on the head that raised the pane menu that is
/// up** (owner follow-up 2026-09-23: a right click is a click).
///
/// The head's whole bar — its body, its `×`, its folder, its `⌄` — raises the
/// pane menu on a right press, so each of them is that menu's button for a
/// right press: the second one pins a peek or closes a pinned menu. A right
/// press on *another* head is a click elsewhere and moves the menu there.
pub(crate) fn a_right_press_is_on_the_pane_menus_head(
    menu: Option<SeatId>,
    target: Option<seats::ChromeTarget>,
) -> bool {
    let Some(menu) = menu else {
        return false;
    };
    matches!(
        target,
        Some(
            seats::ChromeTarget::PaneHeader(seat)
                | seats::ChromeTarget::PaneClose(seat)
                | seats::ChromeTarget::PaneFiles(seat)
                | seats::ChromeTarget::PaneMenu(seat),
        ) if seat == menu
    )
}

pub(crate) fn press_pins_a_peek(
    verdict: OwnPress,
    gate: Option<&mut profiles::ChevronGate>,
) -> OwnPress {
    match gate {
        Some(gate) if verdict == OwnPress::Spent && !gate.is_pinned() => {
            gate.pin();
            OwnPress::Pinned
        }
        _ => verdict,
    }
}

/// **Whether a glance may arm over a row, given who holds the glass and whether
/// that row is drawn inside the flyout itself** (user ruling 2026-09-07,
/// `docs/DESIGN.md` §7.58).
///
/// [`HoverFloat::free`] asked of a *row* instead of of the window, and the one
/// exception the ruling adds to the list above. The list is about panels that
/// half-cover each other, and it earns that by being a rule about **independent**
/// clocks: two surfaces that know nothing of one another, arriving over the same
/// pixels. A glance raised by a row of the flyout is not independent of it — it is
/// placed against the flyout's own frame, it holds the flyout open while the hand
/// is in it ([`Runtime::drive_float_hover`]), and it dies with it
/// ([`Runtime::forget_dead_float_gestures`]). The pair is one region with two
/// rectangles in it, which is exactly what [`crate::file_peek::corridor`] already says
/// about a card and its row.
///
/// **`Menu` still outranks both**, and that is not an oversight: a press outranks
/// every hover on this list, and a flyout row under an open menu is a row under a
/// menu. So the exception is spent on the one arm it is about and the other three
/// answers are [`HoverFloat::free`]'s, unchanged.
///
/// A free function of the two facts for [`HoverFloat::holding`]'s reason: the
/// thing that goes wrong here is a *policy*, and a policy that needs a live
/// window, a pointer and a clock to exercise is a policy nobody exercises.
pub(crate) fn glance_may_arm(held: Option<HoverFloat>, row_is_in_the_flyout: bool) -> bool {
    match held {
        Some(HoverFloat::Flyout) => row_is_in_the_flyout,
        held => held.is_none_or(|who| who == HoverFloat::Glance),
    }
}

/// **"A wheel notch belongs to the pane it is over"** (user ruling, 2026-08-15)
/// — the wheel ruling, as a function of the three facts it turns on.
///
/// A function rather than a run of `if`s inside the event handler, because the
/// ruling is a claim about a decision and a decision that cannot be named cannot
/// be pinned. Everything the handler needs the window for — the accumulators,
/// the PTY, the projection — happens *after* this returns, so the part that is a
/// policy is testable and the part that is plumbing is not asked to be.
///
/// **Focus is not one of the facts, and its absence from the signature is the
/// ruling.** One law for both screens: the pointer names the pane, and what that
/// pane is *doing* — a shell with scrollback, or a program that has taken the
/// whole screen — decides only whether the notch scrolls our own buffer or is
/// spoken to that pane's child. Which pane holds the keyboard decides neither.
///
/// The bug this replaces (user report, 2026-08-15): the two forwarding routes
/// each required the target to be focused, on the reasoning that a mouse
/// report's row and column mean something only to the shell that measured them.
/// They do — and they are measured in *the pane the pointer is in*, which is the
/// pane being addressed, so the coordinates were never the problem. What the
/// focus gate actually produced was an unfocused alternate-screen pane falling
/// through to [`WheelRoute::Local`], where "local" means scrolling an alternate
/// screen's scrollback, which by definition is empty: the wheel over an
/// unfocused TUI moved nothing and said nothing. Hovering a pane running Claude
/// Code and turning the wheel did *nothing at all* until you clicked it first.
///
/// The child's own wishes are still respected exactly as before, and that is the
/// half that was never about focus: mouse tracking on, and the notch is an SGR
/// report; tracking off but alternate scroll on, and it is the arrow-key
/// emulation; neither, and [`WheelRoute::Nothing`] — a program that owns its
/// screen and asked for no wheel keeps it, whether or not you are typing in it.
///
/// Two overrides stand above all of that, and both are about *our* view rather
/// than the child's: Shift is the explicit local override, and an
/// alternate-screen pane already displaced into local review stays there until
/// it is scrolled back to rest.
/// **Whether this notch over a terminal is a text-size step** (ticket 37) — the rung
/// `Runtime::mouse_wheel` asks after it has chosen the terminal and before the math-block pan
/// and [`wheel_route`] are asked anything.
///
/// Yes exactly when the gesture's own modifier is held and nothing else
/// ([`input::text_size_wheel_held_on`]) and the notch has a vertical component: a report that is
/// sideways only falls through to the routes it had, which is `scroll_web_page`'s own `y != 0`
/// rule. Nothing about the pane is asked — which screen it is on, whether its program reads the
/// mouse, whether its view is scrolled — because the size is the pane's on every one of them.
pub(crate) fn wheel_steps_text_size(
    modifiers: ModifiersState,
    platform: bt_platform::HostPlatform,
    delta: MouseScrollDelta,
) -> bool {
    input::text_size_wheel_held_on(modifiers, platform) && wheel_zoom_notches(delta) != 0.0
}

pub(crate) fn wheel_route(
    shift: bool,
    modes: bt_term::TerminalModes,
    target_is_scrolled: bool,
) -> WheelRoute {
    // Sticky local review: while the alternate-screen viewport is displaced into
    // the projection-local overflow (Shift+wheel entered it), the user is looking
    // at displaced pixels, not the application's live pane — forwarding bytes
    // there would scroll a surface the user cannot see. Plain wheel therefore
    // stays local in both directions; scrolling back to the resting bottom
    // (offset 0) exits and restores forwarding.
    if modes.alternate_screen && target_is_scrolled {
        return WheelRoute::Local;
    }
    if !shift && modes.mouse_tracking != MouseTracking::Off {
        return WheelRoute::MouseReport;
    }
    if modes.alternate_screen {
        // Shift is the explicit local override for reviewing projection-only
        // rows displaced above this screen.
        if shift {
            return WheelRoute::Local;
        }
        if modes.alternate_scroll {
            return WheelRoute::ArrowKeys;
        }
        // A program that owns the screen and asked for neither protocol has
        // declined the wheel. Scrolling its empty alternate scrollback instead
        // would be motion nobody asked for and nobody would see.
        return WheelRoute::Nothing;
    }
    WheelRoute::Local
}

/// **`Shift` names the axis, and it is not a third meaning for the key** — the
/// horizontal-scroll plan's §1c entry gesture, decided as a function of the three
/// facts it turns on.
///
/// A function beside [`wheel_route`] and for its stated reason: this is a claim
/// about a decision, and a decision that cannot be named cannot be pinned.
///
/// # Why `Shift`, given §7.1.6b′ says it is spent twice already
///
/// That paragraph's survey is right and its conclusion is about the **card
/// column**, which is chrome. On a *pane* the other two keys are not free at all,
/// and it is the same paragraph that says so:
///
/// * `Alt` is the one modifier that reaches the child — it is a bit in the SGR
///   mouse report. Taking `Alt`+wheel here would take a gesture out of `tmux`'s
///   and `vim`'s hands, and this window does not do that.
/// * `Ctrl` is the chord every desktop reserves for scale. §7.1.6b′ spends it on
///   nothing precisely so that door stays shut, and the web preview has since
///   opened it as a *zoom* — the meaning it was being kept for.
/// * `Shift` is already the key that means **"this notch is this window's view
///   and not the program's"** (§7.1.5f on the wheel), which is what
///   [`wheel_route`] above has just finished deciding. It is also already the key
///   that means "the other axis" on the one surface in this window that has two
///   (`scroll_preview_body`). Here those are the same sentence: the notch is this
///   window's view, and the view is being moved along the axis it has.
///
/// So `Shift`+wheel over a terminal pane still never sends a byte, exactly as
/// before. The only thing that changes is *which way the view moves*, and it
/// changes only where there is a second way for it to move.
///
/// # What decides that there is one
///
/// `has_column_axis` is `max_x_origin > 0` — the very predicate the foot bar is
/// drawn by. **One predicate, so the gesture and the picture can never disagree**:
/// if `Shift`+wheel moves this pane sideways then this pane has a bar to show for
/// it, and if it does not then there is nothing down there either.
///
/// Read the other way round, which is how it should be explained: with wrapping
/// on — the default, and every pane this product has ever drawn — a pane's
/// content is exactly as wide as the pane, so there is no second axis and nothing
/// about the wheel changes at all.
///
/// # And a wheel that already points sideways
///
/// A tilt wheel and a trackpad's second axis have been reported to this window
/// all along and dropped on the floor by every terminal path. They need no
/// modifier: a report on the x axis is a reader saying "sideways" in the
/// platform's own words, and the only reason to ask for `Shift` as well would be
/// that we had not listened.
///
/// # And a pane with rows this gesture is the only way to reach
///
/// **The rule, in one sentence: `Shift`+wheel scrolls the axis the pane has to
/// offer — the rows a formula displaced above the pane when there are any, and
/// otherwise the columns of a line longer than the pane.**
///
/// `shift_only_rows` is the first half of that, and it is asked of the
/// pane rather than of the key. On the **alternate screen** the plain wheel
/// belongs to the program ([`wheel_route`]), so the rows a typeset formula pushed
/// above the pane have exactly one gesture that reaches them — the one the chip
/// names, `N rows above · Shift+wheel` — and a pane that also happened to have a
/// second axis would otherwise answer that chip by moving sideways. On the
/// **primary screen** every one of those rows is a plain notch away, so the key
/// is free to mean the other axis, and the promise the settings line makes about
/// a long line ("Scroll sideways with Shift+wheel") is kept word for word.
///
/// A sideways report without `Shift` is unchanged by any of this: it still says
/// "sideways" in the platform's own words and is still taken at its word.
pub(crate) fn wheel_axis(
    shift: bool,
    sideways: bool,
    shift_only_rows: bool,
    has_column_axis: bool,
) -> WheelAxis {
    if !has_column_axis {
        // A pane with one axis has one answer, and it is the one it has always
        // given. This arm is what keeps `Shift`'s old meaning intact everywhere
        // it used to matter — including the alternate screen, whose flattened
        // domain is empty, so a full-screen program's local review is reached by
        // exactly the gesture that reached it before.
        return WheelAxis::Rows;
    }
    if shift && shift_only_rows {
        // Displaced rows first: the key is being spent on the one axis of this
        // pane nothing else can move.
        return WheelAxis::Rows;
    }
    if shift || sideways {
        return WheelAxis::Columns;
    }
    WheelAxis::Rows
}

pub(crate) fn recoverable_wheel_scroll_amount(
    result: std::result::Result<bt_platform::WheelScrollAmount, String>,
) -> bt_platform::WheelScrollAmount {
    match result {
        Ok(amount) => amount,
        Err(error) => {
            const FALLBACK_WHEEL_LINES: u32 = 3;
            crate::diagnostics::stderr_line(format!(
                "system wheel scroll setting unavailable; using {FALLBACK_WHEEL_LINES} lines: {error}"
            ));
            bt_platform::WheelScrollAmount::Lines(FALLBACK_WHEEL_LINES)
        }
    }
}

/// **How many pixels of travel one forwarded wheel report stands for** (0.4.9 plan row 117):
/// the height of the notch the local road scrolls, which is the system's lines per notch times the
/// addressed pane's cell, or its whole screen of `rows` for "one screen at a time".
///
/// One notch-equivalence for the wheel and for pixels: a detent sends a program one report and
/// scrolls a local pane this far, so this far of a finger or a trackpad sends it one report too,
/// and a program that steps its rows per report the way the system's lines-per-notch says moves
/// the content about as far as the hand went. On macOS the system's answer is one line a notch
/// (`bt_platform::wheel_scroll_amount`), so a trackpad there still reports once a cell.
///
/// **At least one line.** "0 lines per notch" is a wheel that scrolls nothing, which is a wish
/// about the wheel; a finger's report still has to stand for some number of pixels, and a notch
/// shorter than a row would turn any pixel of travel into reports without end.
pub(crate) fn pixels_per_reported_notch(
    amount: bt_platform::WheelScrollAmount,
    cell_px: f64,
    rows: f64,
) -> f64 {
    match amount {
        bt_platform::WheelScrollAmount::Lines(lines) => f64::from(lines.max(1)) * cell_px,
        bt_platform::WheelScrollAmount::Page => rows * cell_px,
    }
}

/// Takes as many whole `unit`s as the accumulated remainder holds and returns the signed count,
/// leaving the sub-unit residue in place. Truncation is symmetric around zero, so reversing the
/// wheel never manufactures motion from residue of the opposite sign.
pub(crate) fn drain_whole_units(remainder: &mut f64, unit: f64) -> i64 {
    let units = (*remainder / unit).trunc() as i64;
    *remainder -= units as f64 * unit;
    units
}

fn protocol_mouse_button(button: MouseButton) -> Option<input::MouseProtocolButton> {
    match button {
        MouseButton::Left => Some(input::MouseProtocolButton::Left),
        MouseButton::Middle => Some(input::MouseProtocolButton::Middle),
        MouseButton::Right => Some(input::MouseProtocolButton::Right),
        MouseButton::Back | MouseButton::Forward | MouseButton::Other(_) => None,
    }
}

fn minimize_owned_window(window: &impl WindowHost) -> Result<()> {
    window.set_minimized(true);
    Ok(())
}

fn press_owned_title_bar(frame: &impl FrameDoor) -> Result<(), String> {
    frame.press_title_bar()
}
