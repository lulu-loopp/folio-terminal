//! `keyboard` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use crate::TextStep;
use crate::ime_outbound::{
    DrawFacts, area_line, cancel_line, caret_line, changed, draw_line, draw_reason, enabled,
    input_line, line, owner_line, ruling_line,
};
use crate::input::Keystroke;
use crate::runtime::floats::file_menu_powers;
use crate::window_seam::prelude::*;
use crate::{
    Composing, ComposingAfter, ComposingEvent, CompositionOrigin, CompositionRuling,
    ImeCaretSource, ImeOwner, KeyboardOwner, LeafId, NewWindowPlan, NoticeHost, PasteAnswer,
    PasteCardKey, Popup, PopupsUp, PreviewSurface, RenameClipboard, RenameExit, RenameVerdict,
    Runtime, Step, TabRename, TextFieldSeat, UserInputKind, git_graph, hang_watch, ime_outbound,
    ime_report, input, keyhint, marks, menubar, profiles, quit, restore, set_option_as_alt,
    settings, shortcuts, text_field, toast,
};
use anyhow::Result;
use bt_layout::{Axis, SeatId};
use bt_render::{
    FrameSource, FrameTrigger, ImeCursorArea, Preedit, SeatViewport, frame_is_alternate_screen,
};
use bt_viewport::ViewportFrame;
use std::time::Instant;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::Ime;
use winit::keyboard::{Key, ModifiersState, NamedKey, NativeKey};

impl<B: Backend> Runtime<'_, B> {
    /// **The hint card's own layer**, or nothing when no hold is being answered
    /// (§7.1.5e′).
    ///
    /// The lines are read out of the effective table on *this* frame rather than
    /// remembered from the frame the card appeared on — the tip's own rule
    /// (`el.title` is rewritten on every paint), and here it earns its keep
    /// twice: a chord recorded in the settings dialog takes effect on the next
    /// press, and the scope a row is in force in moves with the keyboard.
    pub(in crate::runtime) fn key_hint_layer(&mut self) -> marks::Band {
        // Recorded at the end and only on the path that paints, so the
        // frame-debt comparison is against what is *on screen* — the tip's own
        // note, one surface over.
        self.window.key_hint_drawn_opacity = None;
        let now = Instant::now();
        // **A card at nought is still drawn**, which is the tip's own answer to
        // the same instant: the frame a fade starts on has an opacity of exactly
        // zero, and a layer skipped there would leave the debt below unpayable
        // for one turn and spend a `WaitUntil` on it. A transparent layer costs
        // one draw of nothing; a spin costs the loop's sleep.
        let Some((held, opacity)) = self.key_hint_on_screen(now) else {
            return marks::Band::default();
        };
        let lines = self.app.shortcuts.hint_lines(held, self.shortcut_focus());
        let caps = shortcuts::live_caps(held);
        let scale = self.window.renderer.scale_factor() as f32;
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
        let Some(layout) = keyhint::place(
            &lines,
            &caps,
            (width as f32, height as f32),
            scale,
            &mut |run, size| renderer.measure_chrome_text(gpu, run, size),
        ) else {
            return marks::Band::default();
        };
        let palette = bt_render::chrome_palette();
        self.window.key_hint_drawn_opacity = Some(opacity);
        keyhint::build(&layout, &palette, scale, opacity)
    }

    /// **Whether this window would answer a hand holding `modifiers`**
    /// (§7.1.5e′).
    ///
    /// Three conditions and they are three different sentences:
    ///
    /// * **The setting.** One row on the General page, default on.
    /// * **Whether a chord would fire at all.** `keyboard_input` answers a
    ///   modal, a gate, a rename and every menu long before `Shortcuts::lookup`
    ///   is asked, so with any of them up the whole table is out of force — and a
    ///   card listing verbs that would not fire is a card telling the reader
    ///   something untrue. Asked of [`Self::keyboard_owner`], which is the
    ///   window's one reading of who has the keys, rather than of a second list
    ///   beside it.
    /// * **Whether *this* hold has anything to say**, which is the same question
    ///   the card's own contents answer. It is here rather than left to
    ///   `keyhint::place`'s empty case for a reason that is not tidiness: a hold
    ///   that was armed, came due and then drew nothing would leave a host
    ///   reporting a card the paint never recorded, the frame debt below would
    ///   never settle, and `ControlFlow::WaitUntil` would be handed an instant
    ///   already in the past on every turn — the pinned definition of a loop that
    ///   never sleeps. A hold with nothing to say is never armed, so it costs no
    ///   wake-up at all.
    ///
    /// The window merely being unfocused is deliberately *not* here: winit stops
    /// reporting modifiers with the window, so a hold cannot survive a blur in
    /// the first place, and `Focused(false)` takes the card down explicitly.
    fn key_hints_offered(&self, modifiers: ModifiersState) -> bool {
        if !self.app.settings_store.loaded().key_hints {
            return false;
        }
        let owner = self.keyboard_owner();
        if owner.rename || owner.git_prompt || owner.menu_or_dialog {
            return false;
        }
        !self
            .app
            .shortcuts
            .hint_lines(modifiers, self.shortcut_focus())
            .is_empty()
    }

    /// The hold this window is answering right now and how solid its card is —
    /// **what should be on the glass**, which is the half of the frame-debt
    /// question the paint cannot be trusted to have recorded.
    ///
    /// The offer is re-asked rather than assumed from the promotion: the
    /// keyboard can move to a surface where the hold says nothing while the card
    /// is still standing, and this is what makes that a card that is no longer
    /// showing rather than a debt nothing can pay.
    fn key_hint_on_screen(&self, now: Instant) -> Option<(ModifiersState, f32)> {
        let held = self.window.key_hint.active()?;
        self.key_hints_offered(held)
            .then(|| (held, self.window.key_hint.opacity(now, self.app.motion)))
    }

    /// Whether the card on screen differs from the card last painted.
    fn key_hint_owes_frame(&self, now: Instant) -> bool {
        self.window.key_hint_drawn_opacity != self.key_hint_on_screen(now).map(|(_, it)| it)
    }

    /// When this window next has hint work: the 800ms while a hold is settling,
    /// the fade's frames until it lands — and nothing at all for a window whose
    /// hands are empty.
    pub(in crate::runtime) fn key_hint_deadline(&self, now: Instant) -> Option<Instant> {
        let next_frame = self.next_animation_deadline();
        if self.key_hint_owes_frame(now) {
            return next_frame;
        }
        let owner =
            self.window
                .key_hint
                .deadline(now, self.app.motion, self.window.frame_clock.interval());
        if self.window.key_hint.is_fading(now, self.app.motion) {
            next_frame
        } else {
            owner.map(|deadline| self.clamp_animation_deadline(deadline))
        }
    }

    /// Note what the modifiers are now, and repaint if the answer moved a card.
    pub(crate) fn note_key_hint(&mut self, now: Instant) -> Result<()> {
        let offered = self.key_hints_offered(self.window.modifiers);
        if self
            .window
            .key_hint
            .observe(self.window.modifiers, offered, now)
            && self.refresh_overlay()
        {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Show a hold whose 800ms has run out, and keep paying the fade's frames
    /// until it lands.
    ///
    /// **A hold that has come due with nothing to say is still promoted**, and
    /// the card simply is not drawn ([`keyhint::place`] answers `None`). The
    /// alternative — refusing to promote — would leave the deadline armed and
    /// already in the past, which is the `WaitUntil` pin's own definition of a
    /// loop that never sleeps.
    pub(in crate::runtime) fn advance_key_hint_if_due(&mut self, now: Instant) -> Result<()> {
        // The tip's own arrangement, for the tip's own reason (closure review
        // O4, 2026-09-18): the eight hundred milliseconds maturing is state and
        // is never paced, and only the fade that follows it is.
        let promoted = self.window.key_hint.activate_if_due(now);
        // Asked only with work: a card that owes no frame asks the gate nothing.
        if !self.paced_frame(promoted, |rt| rt.key_hint_owes_frame(now)) {
            return Ok(());
        }
        if self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **The hand answered, so the question is spent** (§7.1.5e′, user ruling
    /// 2026-08-25).
    ///
    /// One function and three doors — a key that is not a modifier, a notch of
    /// the wheel, a button going down — because "what spends a hold" is one
    /// sentence and three copies of it are three chances for the next gesture to
    /// be added to two of them. The card was born knowing only about the
    /// keyboard, and the report that ended that is `Ctrl`+wheel zooming a page:
    /// a hold being answered over and over while the card hangs there insisting
    /// the hand has forgotten something.
    ///
    /// **The bare-modifier exemption is not here**, and that is deliberate: it
    /// belongs to the keyboard, which is the only door at which a modifier can
    /// *be* the gesture. A wheel notch and a mouse button are never one, so a
    /// guard repeated at those two doors would be a guard that can never fire
    /// and a reader would have to work out why.
    ///
    /// It answers nothing and consumes nothing — there is no path from here that
    /// can stop an event — which is how "the hint never takes a gesture" stays
    /// structural rather than remembered.
    pub(in crate::runtime) fn spend_key_hint(&mut self) -> Result<()> {
        if self.window.key_hint.spend(self.window.modifiers) && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Take the card down without closing the offer — the window losing focus, a
    /// menu opening. See [`keyhint::KeyHintHost::hide`].
    fn hide_key_hint(&mut self) -> Result<()> {
        if self.window.key_hint.hide() && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **The window lost the keyboard** — the keyboard's door for the blur, the
    /// one place outside this module's own events that its two window facts are
    /// written.
    ///
    /// The key-hint card is hidden and not spent: nothing was pressed, so a hand
    /// that comes back still holding `Ctrl` is answered again. Nothing is drawn
    /// here; the blur's own frame carries the card's going.
    ///
    /// The input method's context is no longer this window's. Nothing is
    /// cancelled or synthesized: IMM32 may synchronously deliver a partial
    /// commit during this transition, and the product decision is to accept it.
    pub(crate) fn blurred(&mut self) {
        self.window.key_hint.hide();
        self.window.ime_active = false;
    }

    /// **Everything a shortcut verb does to the process**, whichever door it
    /// came through.
    ///
    /// One function for the pointer and the keyboard alike, for
    /// `apply_settings_choice`'s reason: a verb reachable two ways whose body
    /// lives on one of them is a verb that half works. The file is written here
    /// and nowhere else, so "the table changed" and "the disk knows" cannot come
    /// apart.
    pub(crate) fn apply_shortcut_edit(&mut self, target: settings::SettingsTarget) -> Result<()> {
        let lines = self.app.shortcuts.editor_rows();
        match target {
            settings::SettingsTarget::RestoreRow(index) => {
                let Some(line) = lines.get(index) else {
                    return Ok(());
                };
                for id in &line.ids {
                    self.app.shortcuts.restore(id);
                }
            }
            // **No confirmation, and that is the ruling** (2026-08-17). This
            // dialog has no dirty gate to route one through — every choice in it
            // is written the instant it is made — so a question here would be
            // the product's first modal over a modal and would owe §7.1.5's Esc
            // ladder a rung of its own. What it discards is exactly the table
            // the user is looking at while they press it, and the file it
            // rewrites is the one file this product invites them to keep open in
            // an editor.
            settings::SettingsTarget::RestoreAll => self.app.shortcuts.restore_all(),
            _ => return Ok(()),
        }
        self.store_keybindings();
        let (rows, shortcuts, profile_lines, scheme_files, values) = self.settings_content();
        let content =
            self.settings_dialog(&rows, &shortcuts, &profile_lines, &scheme_files, &values);
        self.window.settings.keep_focus_reachable(content);
        Ok(())
    }

    /// Write the table's departures to `keybindings.json`.
    ///
    /// The departures and not the table: [`shortcuts::Shortcuts::overrides`]
    /// derives them by walking the effective table beside the defaults, so a row
    /// a user has put back leaves no line behind and a later build is free to
    /// retune a chord nobody touched.
    pub(crate) fn store_keybindings(&mut self) {
        let overrides = self
            .app
            .shortcuts
            .overrides()
            .into_iter()
            .map(|entry| bt_persist::BindingOverrideV1 {
                action: entry.id,
                chord: entry.chord,
            })
            .collect();
        self.app.keybindings_store.store(overrides);
    }

    /// Say once, on the window, that `keybindings.json` could not be used.
    ///
    /// **A notice and not a silent fallback**, because the fallback is invisible
    /// by construction: the shortcuts simply work the way they always did, and a
    /// user whose customisations have quietly stopped applying has no way at all
    /// to find out. `Error` rather than `Info` for the same reason §7.1.6h gives
    /// the kind to Git's refusals — something the user asked for did not happen.
    pub(crate) fn announce_keybindings_fault(&mut self) -> Result<()> {
        let Some(fault) = self.app.keybindings_fault.take() else {
            return Ok(());
        };
        self.toast(
            toast::ToastKind::Error,
            toast::ToastAnchor::Window,
            None,
            fault,
        )
    }

    /// **Whether a held modifier raises the hint card** (§7.1.5e′).
    ///
    /// The key is stored and nothing else is invalidated, because nothing else
    /// holds a copy: the card is derived from the effective shortcut table and
    /// this key on the frame it is drawn, and the key is read through
    /// [`Self::key_hints_offered`] at every door. It is the application's
    /// setting, so the other windows learn it the way they learn all of them —
    /// see `settle_application_change` — and this window learns it on the next
    /// turn, where `note_key_hint` takes down a card the reader has just
    /// switched off.
    pub(crate) fn apply_key_hints(&mut self, enabled: bool) -> Result<bool> {
        let mut settings = self.app.settings_store.loaded().clone();
        settings.key_hints = enabled;
        if !self.app.settings_store.store(settings) {
            return Ok(false);
        }
        // A card standing over the row that has just switched it off is the one
        // frame this change must not leave on the glass, so it is taken here
        // rather than waited for.
        if !enabled {
            self.hide_key_hint()?;
        }
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// Carry out one row of the shortcut registry.
    ///
    /// Every arm is a call into a verb that already exists for the pointer to
    /// reach: a shortcut is a second door onto the same room, never a second
    /// implementation of it.
    pub(crate) fn run_shortcut(&mut self, action: shortcuts::Action) -> Result<()> {
        match action {
            // I86: the keyboard's new tab is the default profile's. Choosing a
            // different one is the strip's `+` menu, which is where the choice
            // is visible.
            shortcuts::Action::NewTab => self.new_tab(),
            // **A debt recorded, not a window opened** (multiwindow slice C).
            // Opening one needs the `ActiveEventLoop`, which lives for the
            // duration of a handler callback and has never been reachable from
            // here; the loop spends this at its own door, exactly as it spends
            // the dirty gate's request to shut. See [`App::pending_new_windows`].
            shortcuts::Action::NewWindow => {
                let id = self.window.window.id();
                self.app.pending_new_windows.push(NewWindowPlan::fresh(id));
                Ok(())
            }
            // **A debt recorded, for the reason above it and one more**
            // (multiwindow slice E2). Opening a window needs the event loop;
            // *quitting* needs every window at once, and a `Runtime` is one
            // window by construction. The loop spends this at its own door — see
            // [`FolioApp::settle_quit`].
            shortcuts::Action::Quit => {
                self.app.ask_to_quit();
                Ok(())
            }
            // I103's chain lives inside `close_pane`: the last pane of a tab
            // closes the tab, and the last tab hands off to the window's own
            // shut flow rather than leaving an empty window behind.
            shortcuts::Action::ClosePane => self.close_pane(self.focused_leaf),
            shortcuts::Action::NextTab => self.step_tab(true),
            shortcuts::Action::PrevTab => self.step_tab(false),
            shortcuts::Action::GotoTab(ordinal) => {
                // Out of range is ignored, not clamped: Ctrl+Shift+9 in a window
                // with three tabs means "the ninth", and there is no ninth. A
                // clamp would silently answer a different question.
                match goto_tab_index(self.window.tabs.len(), ordinal) {
                    Some(index) => self.activate_tab(index, false),
                    None => Ok(()),
                }
            }
            shortcuts::Action::ReopenClosed => self.reopen_recent(0),
            // Bound, claimed, and deliberately inert. The attention queue (P1-8)
            // and the command palette (P1-9) were ruled and keyed but unbuilt;
            // the row was real so that nothing else took the chord and no byte
            // leaked to the shell in the meantime. Same latitude as the formulas
            // switch: the seat exists before the machine that sits in it.
            //
            // The picture-in-picture slots join them (2026-08-17), one rung
            // further out: they are claimed *and* unassigned, so nothing arrives
            // here until a user gives one of them a chord. That is the shape the
            // ruling asked for — "a summon key is per-slot configurable, and the
            // prototype's default is only a default" — and it is why this arm
            // exists before the window it summons does.
            // **P1-8 landed** (§7.1.6b′ F3): the row is no longer inert. It walks
            // the attention queue oldest-first and puts the keyboard in the pane
            // it lands on — the same `activate_tab` a card's own click makes, so
            // in focus mode a jump *is* the stage changing.
            shortcuts::Action::JumpAttention => self.jump_to_attention(),
            shortcuts::Action::SummonPip(_) => Ok(()),
            // **The row this window usually never sees** (§7.54). The chord is
            // claimed from Windows with `RegisterHotKey` and a claimed chord is
            // taken out of the input stream before any window is handed it, this
            // one included - so a press that arrives *here* is a press Windows
            // did not claim, which means the claim was refused. Another program
            // holds the key, and the reader is inside Folio pressing it anyway.
            //
            // Answering it is the honest reading of the row rather than a
            // fallback: a chord in this table is a chord this window answers, and
            // where it is read depends on who managed to claim it. It leaves a
            // bit rather than acting, on `settle_quake`'s own rule - the press
            // and the window it opens belong to the loop's turn.
            shortcuts::Action::SummonQuake => {
                self.app.quake.press();
                Ok(())
            }
            // **P1-9 landed too** (DESIGN.md §7.55). The palette gave its chord
            // back on 2026-08-28 rather than draw a key with nothing behind it,
            // and took it again in v0.2 with the verb in hand. It is chrome and
            // not content, so this arm raises a popup over a window that stays
            // visible underneath rather than opening anything that owns a seat.
            shortcuts::Action::CommandPalette => self.open_command_palette(),
            // The glyph names the divider it draws, as in Windows Terminal: the
            // minus lays a horizontal rule across the pane and the new shell
            // opens below it; the equals stands a vertical one and the new shell
            // opens beside it.
            shortcuts::Action::SplitHorizontal => self.split_focused_terminal(Axis::Col),
            shortcuts::Action::SplitVertical => self.split_focused_terminal(Axis::Row),
            // **The chord with no direction in its name**, and therefore the
            // chord the `Split direction` setting governs (user ruling,
            // 2026-08-16). Its default is still Windows Terminal's
            // `duplicatePane` rule — `split: "auto"`, cut across the pane's
            // longer side, so the two halves come out as square as the pane
            // allows and a wide pane never becomes two slivers — but a user who
            // has said `Right` or `Down` has said it about this chord too. The
            // two chords one line up name their own rule and are untouched.
            shortcuts::Action::DuplicatePaneSplit => {
                self.split_focused_terminal(self.duplicate_split_axis())
            }
            // **The keyboard's door onto §7.1.6l** (user ruling 2026-08-25, B7),
            // and it is the same door the head's double-click and the `⌄` menu's
            // row already walk through — `toggle_pane_zoom`, once, so the three
            // gestures cannot drift into meaning three things.
            //
            // The subject is the focused pane and not the hovered one: a chord
            // answers for wherever the keyboard is, which is the same rule
            // `close-pane` one arm up already follows.
            shortcuts::Action::ZoomPane => self.toggle_pane_zoom(self.focused_leaf),
            // The pane holding the keyboard, through the one door (ticket 37). The rows are in
            // force only while a terminal holds it, so the focused leaf is that terminal.
            shortcuts::Action::TextLarger => {
                self.step_pane_text_scale(self.focused_leaf, TextStep::Larger, 1)
            }
            shortcuts::Action::TextSmaller => {
                self.step_pane_text_scale(self.focused_leaf, TextStep::Smaller, 1)
            }
            shortcuts::Action::TextActualSize => {
                self.step_pane_text_scale(self.focused_leaf, TextStep::Actual, 1)
            }
            // The keyboard door onto the files column, and the `˅` menu's
            // `Files pane` row is the mouse one. Both are `toggle_files_pane`,
            // so neither can drift into meaning something the other does not.
            shortcuts::Action::FilesPane => self.toggle_files_pane(),
            // R28. It answers for the column's page and for nothing else, so a
            // window with no column and a window whose Git panel is switched off
            // both get the same silence.
            shortcuts::Action::GitPage => self.toggle_git_page(),
            shortcuts::Action::OpenSettings => self.toggle_settings_panel(),
            // **Door 2 of two** (§7.1.6b′ ②): one chord, both directions,
            // because the mode is one bit and the Appearance row shows which way
            // it is set. A separate "leave" key would be a second truth about the
            // same bit.
            shortcuts::Action::ToggleFocusMode => self.toggle_focus_mode(),
            // Ruling 9's row, dispatched like every other: the same verb the
            // header's save button and the editor's own `Ctrl+S` reach.
            shortcuts::Action::SavePreview => self.save_preview(),
            // T3's two rows, dispatched beside the save because they are reached
            // the same way: the buffer the keyboard's surface is looking at, and
            // silence on a surface with nothing to type into.
            shortcuts::Action::UndoPreview => self.step_preview_history(Step::Back),
            shortcuts::Action::RedoPreview => self.step_preview_history(Step::Forward),
            // §7.1.5c ③, and the whole of it: the walk is over the **full**
            // history, never over the ticks the rail happened to draw. A
            // collapsed bucket is a density decision made by a painter with a
            // pane's height to fit into, and the keyboard is not looking at the
            // pane.
            shortcuts::Action::PrevCommandMark => self.step_command_mark(Step::Back),
            shortcuts::Action::NextCommandMark => self.step_command_mark(Step::Forward),
            // §7.1.5d. Both chords of the row arrive here — the alias is a
            // second chord, never a second verb — and so will the `Find…` a
            // menu will one day carry.
            shortcuts::Action::OpenSearch => self.open_search(self.search_host_seat()),
            // B81's second stance: the capsule is up, the hands are back on the
            // shell, and the function key still walks. `Enter` cannot do this —
            // it belongs to the shell the moment the caret leaves the box.
            shortcuts::Action::NextMatch => self.step_search(true),
            shortcuts::Action::PrevMatch => self.step_search(false),
            // §7.7 W2 ④: the one rung of the Escape ladder that a page can be
            // standing under while still owning the key. On a terminal the
            // ladder has already answered and this arm is unreachable — see
            // [`shortcuts::Action::CloseSearch`].
            shortcuts::Action::CloseSearch => {
                self.close_search()?;
                Ok(())
            }
            shortcuts::Action::WebAddress => self.open_web_address(),
            shortcuts::Action::WebDevTools => self.open_web_dev_tools(),
            // §7.7 ⑨: the row above with the scope taken off, which makes it a
            // different verb — the page's own key can assume a page, and a key
            // that answers with the hands on a shell has to be able to make one.
            shortcuts::Action::WindowAddress => self.open_address_here(),
        }
    }

    /// The keyboard half: typing goes here now.
    ///
    /// Guarded on there being a session at the seat, because a files column has
    /// nothing to type into and a folder tab has no shell at all — the guard
    /// every focus move in this window carries, written once.
    ///
    /// **A composition does not come with it** (review 2026-09-17 P2-b), and
    /// this door no longer says so itself (plan row 118). It used to cancel a
    /// shell's composition here, on the argument that this was the one place
    /// `focused_leaf` moves; it is not — a tab switch moves it by moving the
    /// tab, and a shell that exits hands it on in `refocus_after_losing`. The
    /// rule now lives once in [`Self::settle_composition_owner`], keyed on the
    /// composition's origin, which names the shell by tab, seat and incarnation
    /// ([`PasteTarget`](crate::PasteTarget)), and is asked at every pass tail and before every
    /// composition event, so every road a shell changes by is answered by it.
    pub(crate) fn take_keyboard_into(&mut self, seat: SeatId) -> Result<()> {
        if !(self.sessions.contains_key(&seat) && self.focused_leaf != seat) {
            return Ok(());
        }
        self.focused_leaf = seat;
        // The frame slot holds the pane that *was* focused. Leaving it would
        // let the next present assert a stale grid against the new pane.
        self.window.last_presented_frame = None;
        Ok(())
    }

    /// Whether a hosted page is the thing typing goes into right now.
    ///
    /// Two facts and both are needed: this window has a page, and the seat it
    /// stands on is the one holding the keyboard. The engine's own `GotFocus` is
    /// *not* asked, and that is deliberate — it arrives one message pump later
    /// than the click that caused it, so a chord pressed in the same breath as
    /// the click would be judged against the focus the window had before it.
    ///
    /// **The layout's focus and never `focused_leaf`** (found on the machine,
    /// 2026-08-22: clicking inside a page and pressing `Ctrl+L` did nothing).
    /// `focused_leaf` names *the shell the keyboard falls back to* — it is only
    /// ever written for a seat that is in `sessions`, which is to say for a
    /// terminal — so a preview seat can never be it, and a predicate written
    /// against it answers `false` on every page there has ever been. What names
    /// the pane a press put the keyboard in is `focused_preview_seat`, which is
    /// the same reading `Focus::preview` one line above already takes.
    pub(crate) fn page_holds_the_keyboard(&self) -> bool {
        self.page_with_the_keyboard().is_some()
    }

    /// **Which page typing goes into right now, docked or floated** (§7.14c,
    /// closing §7.14b 挂账 ⓑ).
    ///
    /// One reading of [`Self::preview_keyboard_surface`] and a fork on what kind
    /// of surface it named, which is the same shape [`super::web::a_page_still_has_a_pane`]
    /// already takes for the same reason: **the float answers instead of the
    /// tree, not beside it.** `pop_out_preview` closes the seat by design, so a
    /// popped-out page has no seat for the layout to focus and never will again
    /// — and a rule written against the tree alone answered "no page has the
    /// keyboard" about the one page a reader had just clicked into. Measured on
    /// the machine before this ticket (`BT_MOUSE_TRACE`): `press_web_page
    /// focus=SeatId(1) page_leaf=Some(LeafId { tab: TabId(1), seat: SeatId(2) })
    /// holds=false`, and [`Self::settle_the_web_keyboard`] duly took the keys
    /// back from the engine on the very next frame.
    ///
    /// A **leaf** and not a seat, because that is what the answer is good for:
    /// the settling loop is keyed by leaf, and a floated page's seat number
    /// names nothing that has a rectangle. [`Self::focused_web_seat`] stays the
    /// seat-shaped question and stays docked-only, because what *it* is for is
    /// hanging chrome off a pane head — see the note there.
    pub(crate) fn page_with_the_keyboard(&self) -> Option<LeafId> {
        let surface = self.preview_keyboard_surface()?;
        // **A surface showing its page's source is not a surface typing goes
        // into a page on** (user ruling 2026-08-27; DESIGN §7.32). It matters
        // now that the source face edits: the ordinary way to reach it is to
        // read the page, press `</>`, and start typing — and the press that read
        // the page had already handed the keyboard to the engine. Without this
        // clause `settle_the_web_keyboard` finds the page still "the typing
        // target", keeps the keys where they are, and every letter goes into a
        // browser that is not even on the glass.
        //
        // Asked here rather than in the settling loop because this is the one
        // sentence both readers share: the loop takes the keyboard back on it,
        // and `Focus::web_page` stops claiming `Ctrl+L` and `F12` on it, which
        // are the page's verbs and not this document's.
        if self.page_source_shown_on(surface).is_some() {
            return None;
        }
        match surface {
            PreviewSurface::Float(id) => self.page_carried_by(id),
            // And not while the quick edit has it: that is answered by
            // `preview_keyboard_surface` above and is a different surface's
            // keyboard, whatever seat is focused underneath it.
            surface => {
                let seat = self.focused_preview_seat()?;
                (self.preview_here(seat) == surface && self.seat_holds_a_page(seat))
                    .then(|| self.leaf_here(seat))
            }
        }
    }

    /// **Whether a shell is the one holding the keyboard** — `InputOwner ==
    /// Terminal` (`docs/DESIGN.md` §7.1.5), asked as one question.
    ///
    /// User report, 2026-08-13: click a files tree or a preview and the
    /// terminal's caret goes on blinking behind you. The split block had already
    /// ruled that an unfocused pane's caret freezes and fades — its argument is
    /// on [`bt_render::seat_caret`] — but it was written when the only way to
    /// lose the keyboard was to focus *another terminal*, so it answered "which
    /// pane" and never "which kind of thing". Every owner below is a way for the
    /// keyboard to leave every shell at once, and against all of them the
    /// window's one lit caret was claiming a keystroke it would not receive.
    ///
    /// **A blink means "typing lands here", and nothing else** (ruling
    /// 2026-08-13). So the answer is the owner, not the focus: the moment the
    /// owner is anything but a terminal, every caret on screen wears the standing
    /// it already had for the pane beside it — steady, and in the faded ink —
    /// and it comes straight back when the owner does.
    ///
    /// The modal is not in the list and does not need to be: a dialog is drawn
    /// over a dimmed window, and `Focused(false)` has already stopped the blink
    /// whenever the window itself lost focus.
    pub(crate) fn keyboard_owner_is_a_shell(&self) -> bool {
        keyboard_owner_is_a_shell(self.keyboard_owner())
    }

    /// Who holds the keyboard, read off the window as it stands.
    ///
    /// One reading for the two questions asked of it — whether a caret may blink
    /// ([`keyboard_owner_is_a_shell`]) and where a composition goes
    /// ([`ime_owner`]) — because the day those two disagree is the day a caret
    /// blinks in a shell that is not receiving the characters.
    pub(crate) fn keyboard_owner(&self) -> KeyboardOwner {
        let owner = KeyboardOwner {
            rename: self.window.rename.is_some(),
            // `Menu` and `Dialog`, which own the keyboard outright while they are
            // up (§7.1.5, and the mock-up's "an open menu owns the keyboard" at
            // 6188).
            // The prompt inside a git context menu, which is a popup and would
            // otherwise be swallowed by the rung under this one.
            git_prompt: self
                .window
                .git_menu
                .as_ref()
                .is_some_and(|menu| menu.prompt.is_some()),
            // The four modals, and then **every popup, through the one reading
            // the key ladder takes** ([`PopupsUp`]): a popup that takes the
            // keyboard away from the shell has to take the keystroke too, and
            // the way to keep those two answers together is to make them one
            // answer.
            menu_or_dialog: self.app.quit.as_ref().is_some_and(quit::Quit::is_asking)
                || self.window.dirty_gate.is_open()
                || self.window.first_run.is_open()
                // The multi-line paste card (0.4.4 ticket 02): modal by the owner's ruling of
                // 2026-09-23, so a drop is refused under it and a composition goes nowhere.
                || self.paste_card_seat().is_some()
                // The update card (0.4.6 U-19): it holds the keyboard while it is up.
                || self.update_card_is_up()
                // The copy-back card (0.4.10 plan row 68d), on the update card's rule.
                || self.copy_back_card_is_up()
                || self.window.settings.is_open()
                // The restore card (0.4.5 ticket 57): it holds the keyboard while it is up, so a
                // drop is refused under it, a composition goes nowhere and no caret blinks.
                || self.restore_card_is_up()
                || popup_takes_the_key(self.popups_up()).is_some(),
            files_tree: self.files_keyboard_seat().is_some(),
            // The graph's search field, when it is the focused preview's and it
            // holds the keyboard.
            graph_search: self
                .preview_keyboard_surface()
                .is_some_and(|surface| self.graph_search_focused(surface)),
            // `PreviewEdit` — and the preview's read-only browsing, which is the
            // same owner wearing its other state: the arrows scroll the document,
            // so they are not the shell's either.
            preview: self.preview_keyboard_surface().is_some(),
            // The search capsule, and only while the caret is in it.
            search: self.window.search.is_focused(),
            // A question strip's field, and only after the person clicked into it.
            question_field: crate::question_card::QuestionFieldHold::holds(
                self.window.question_field.as_ref(),
            ),
            palette: self.window.palette.is_some(),
            // A text field of the settings dialog, in the key ladder's own words.
            settings_field: self.settings_field_holds_the_keyboard(),
        };
        self.trace_ime_owner(owner);
        owner
    }

    /// The composition the **terminal** is entitled to draw.
    ///
    /// One `preedit` field for the window, because there is one composition, and
    /// one owner for it: letters being composed belong wherever the keyboard is,
    /// so a composition made in the preview must not also be overlaid on the
    /// grid behind it. Held as one field rather than two so that the rung which
    /// leaves the editing keys to the IME mid-composition
    /// (`input::is_ime_owned_key`) keeps working for both owners without being
    /// told which one is composing.
    pub(in crate::runtime) fn shell_preedit(&self) -> Option<&Preedit> {
        matches!(ime_owner(self.keyboard_owner()), ImeOwner::Shell)
            .then_some(self.window.preedit.as_ref())
            .flatten()
    }

    /// The caret of whichever **field** holds the keyboard, in window pixels.
    ///
    /// Reached only through [`ime_caret_source`], which is why the three rungs
    /// that are not a field answer `None` here rather than being asked to
    /// invent one: this function measures, it does not decide.
    ///
    /// Every arm reads the rectangle its **painter** used — the capsule's own
    /// `caret_line`, the toolbar's `graph_search_field`, the prompt's
    /// `caret_line`, the strip's recorded box — because a candidate list placed
    /// from a second derivation is a list that stands beside the caret it claims
    /// to follow. The `y`/`height` are the field's whole line box rather than
    /// the bar drawn inside it: what winit is being told is which strip of the
    /// window the candidate list may not cover, and a rectangle inset by the
    /// caret's own four pixels is four pixels of the field the list would sit on.
    fn field_ime_caret(&mut self, owner: ImeOwner) -> Option<ImeCursorArea> {
        let scale = self.window.renderer.scale_factor() as f32;
        let line = match owner {
            ImeOwner::Rename => self.window.rename_caret_line?,
            ImeOwner::GraphSearch => {
                let surface = self.preview_keyboard_surface()?;
                let rects = self.graph_toolbar_rects(surface)?;
                let toolbar = self
                    .window
                    .git_graphs_shown
                    .get(&surface)?
                    .toolbar
                    .as_ref()?;
                git_graph::graph_search_field(rects, toolbar, scale)?.caret
            }
            ImeOwner::GitPrompt => self.git_menu_layout()?.prompt_rects()?.caret_line(scale),
            // The document's own caret, which is measured in rows and columns
            // rather than in a prefix's width — the one field here whose box is
            // not a box somebody typed a line into.
            ImeOwner::Preview => return self.preview_ime_cursor_area(),
            ImeOwner::Search => {
                let capsule = self.search_capsule()?;
                let (_, _, caret_x) = self.search_field_look();
                capsule.caret_line(caret_x, scale)
            }
            // The strip's recorded field box and the caret offset its painter drew at.
            ImeOwner::QuestionField => {
                let seat = self.window.question_field.as_ref()?.seat;
                let bar = &self.window.notice_layouts.get(&NoticeHost::Seat(seat))?.bar;
                let field = bar
                    .verbs
                    .iter()
                    .find(|(verb, _)| *verb == crate::notice::NoticeVerb::QuestionField)?
                    .1;
                let caret = bar.field.as_ref()?.1?;
                let x = field[0] + crate::notice::question_field_pad(scale) + caret;
                [x, field[1], x + 1.0, field[3]]
            }
            // The very rectangle the painter struck the caret in — one
            // derivation, read twice, which is what stops a candidate list from
            // drifting away from the letters it is offering to finish.
            ImeOwner::Palette => self.window.palette_layout.as_ref()?.caret_line(),
            // The painter's own caret, through the one function `push_field` strikes it with.
            ImeOwner::SettingsField => self.settings_field_caret_line()?,
            // Not a field. `ime_caret_source` sends neither of these here, and a
            // rectangle invented for them would be a candidate list following a
            // caret that is receiving nothing.
            ImeOwner::Modal | ImeOwner::FilesTree | ImeOwner::Shell => return None,
        };
        Some(ime_cursor_area_of(line))
    }

    /// **The one door.** Whoever holds the keyboard hands the IME its caret.
    ///
    /// `grid` is the frame just composed, when this is being called from the pass
    /// that made one; without it the terminal's rung simply has nothing to say
    /// this turn, which is correct — the grid's caret moves when a frame moves.
    ///
    /// Called from the event loop's own tail as well as from the publish, so
    /// "every frame the caret can move" needs no list of the ways it can move: a
    /// keystroke, a scroll, a resize and a capsule relaid all wake the loop.
    ///
    /// **It only says which area is wanted** (ticket 63). The system is told by
    /// [`Self::flush_ime_cursor_area`], once at the turn's tail, so a burst of
    /// moves in one turn is one call, an area equal to the one told is none, and
    /// moves faster than 60Hz are held to one call per slot ([`ImeCursorSlot`]).
    ///
    /// **Two takers of the one area** (T-CARET-EVERY-LAYOUT, 2026-10-27). The input
    /// method's forms ([`WindowRuntime::ime_cursor`]) are wanted only while a
    /// composition is in progress, exactly as before. The system caret
    /// ([`WindowRuntime::system_caret`]) is wanted whenever a text owner holds this
    /// window's keyboard, composing or not: it is what Magnifier, the emoji panel
    /// and every `GetGUIThreadInfo` reader follow. It is taken down when no text
    /// owner holds it — a modal, a files column, a hosted page (whose engine keeps
    /// its own caret), or a window without the focus: a Win32 caret is the
    /// thread's, so a background window's caret would be the focused one's taken.
    /// A text owner with nothing to say this turn (the grid between frames, a
    /// caret in a gap between blocks) leaves the caret where it stands.
    ///
    /// **Fed on Windows alone** ([`SYSTEM_CARET_FED`], review F5): the Mac's
    /// `ImeSystemCaret` is a no-op, so there the offer is what it was before this
    /// ticket — nothing outside a composition, and no caret slot to wake for.
    pub(in crate::runtime) fn offer_ime_caret(&mut self, grid: Option<&ViewportFrame>) {
        let may_hold_the_caret = SYSTEM_CARET_FED && self.window.window_focused;
        if !may_hold_the_caret && !self.window.ime_active {
            self.vacate_system_caret();
            return;
        }
        let owner = ime_owner(self.keyboard_owner());
        let source = ime_caret_source(owner);
        let caret_owner = may_hold_the_caret
            && source != ImeCaretSource::Nowhere
            && !self.page_holds_the_keyboard();
        if !caret_owner {
            self.vacate_system_caret();
        }
        let area = match source {
            ImeCaretSource::Nowhere => return,
            ImeCaretSource::Field => self.field_ime_caret(owner),
            // The grid's caret, for the input method only while the shell is the
            // one composing (`ime_owner` says the keyboard is the shell's), and for
            // the system caret whenever the shell holds the keyboard. A terminal
            // that keeps printing behind a preview being typed into still
            // publishes frames, and each of them used to drag the candidate window
            // back to the grid's caret — under the pointer's own reading, the
            // candidate list would sit over the shell while the letters went into
            // the file; the owner rung keeps both takers on the preview.
            // `grid` is the focused pane's frame, composed this pass at that pane's own metrics
            // (ticket 37), so the caret rectangle is measured in the same cells.
            ImeCaretSource::TerminalCursor => grid
                .zip(self.focused_pane().map(|leaf| leaf.view.metrics))
                .map(|(frame, metrics)| {
                    terminal_ime_cursor_area(&self.window.renderer, metrics, frame)
                }),
        };
        let Some(area) = area else {
            return;
        };
        if self.window.ime_active {
            if ime_outbound::enabled() {
                self.trace_ime_area(area, "wanted");
            }
            self.window.ime_cursor.want(area);
        }
        if caret_owner {
            self.window.system_caret.want(area);
        }
    }

    /// **No text owner holds this window's keyboard: the system caret goes**
    /// (T-CARET-EVERY-LAYOUT). Its slot forgets what it was wanted and told, and a
    /// caret that was standing is destroyed — once, not every turn the window
    /// stays without one.
    pub(in crate::runtime) fn vacate_system_caret(&mut self) {
        let standing = self.window.system_caret.last_told().is_some();
        self.forget_system_caret();
        if standing {
            hang_watch::during(hang_watch::Station::ImeCaretDestroy, || {
                self.destroy_ime_caret("no_text_owner")
            });
        }
    }

    /// The system caret's slot forgets what it was wanted and told — the window
    /// blur's half, whose destroy is its own (T-CARET-EVERY-LAYOUT).
    pub(in crate::runtime) fn forget_system_caret(&mut self) {
        self.window.system_caret.reset();
    }

    /// One key, with the terminal menu holding the keyboard.
    ///
    /// The file menu's four rules verbatim — Esc closes, the arrows walk,
    /// Enter/Space run, everything else is swallowed — because §7.1.3's
    /// 「可键盘化」 is a promise about context menus rather than about file rows,
    /// and a menu that could not be walked would be the one menu in this window
    /// reachable only by a pointer. Since §7.1.6i's floor it also carries the
    /// pane menu's two extra rules, for the same reason that menu carries them:
    /// `→` on a heading opens its child, `←` inside one shuts it, and Esc unwinds
    /// one layer at a time rather than dismissing the whole menu from inside the
    /// child.
    fn term_menu_key(&mut self, event: &Keystroke) -> Result<()> {
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                if !event.repeat && !self.set_term_submenu(false)? {
                    self.close_term_menu()?;
                }
            }
            Key::Named(NamedKey::ArrowRight)
                if matches!(
                    self.window.term_menu.as_ref().and_then(|menu| menu.hover),
                    Some(profiles::TermMenuHover::Row(entry)) if entry.has_submenu()
                ) =>
            {
                self.set_term_submenu(true)?;
            }
            Key::Named(NamedKey::ArrowLeft)
                if matches!(
                    self.window.term_menu.as_ref().and_then(|menu| menu.hover),
                    Some(profiles::TermMenuHover::Submenu(_))
                ) =>
            {
                self.set_term_submenu(false)?;
            }
            // Repeats on the travel keys and nowhere else: holding an arrow down
            // is one continuous "further", and holding Enter is not one
            // continuous "again".
            //
            // **The walk stays on the parent while a child is up.** The child is
            // the profile list, and it is walked by the pane menu's own keyboard
            // in the head; here it is a pointer surface with an `←` out of it,
            // which is the same promise this menu's other rows keep.
            Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::ArrowUp) => {
                let forwards = matches!(event.logical_key, Key::Named(NamedKey::ArrowDown));
                if let Some(menu) = self.window.term_menu.as_mut() {
                    let current = match menu.hover {
                        Some(profiles::TermMenuHover::Row(entry)) => Some(entry),
                        Some(profiles::TermMenuHover::Submenu(_)) | None => None,
                    };
                    menu.lit_by = profiles::LitBy::Keyboard;
                    menu.hover = profiles::term_menu_step(
                        current,
                        menu.subject,
                        forwards,
                        menu.pane,
                        menu.lone,
                    )
                    .map(profiles::TermMenuHover::Row);
                }
                if self.refresh_overlay() {
                    self.present_chrome_change()?;
                }
            }
            Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                if !event.repeat
                    && let Some(hover) = self.window.term_menu.as_ref().and_then(|menu| menu.hover)
                {
                    match hover {
                        // The heading opens its child rather than running, which
                        // is what `→` does and what a click does.
                        profiles::TermMenuHover::Row(entry) if entry.has_submenu() => {
                            self.set_term_submenu(true)?;
                        }
                        profiles::TermMenuHover::Row(entry) => {
                            self.run_term_menu_row(profiles::TermMenuHit::Row(entry))?;
                        }
                        profiles::TermMenuHover::Submenu(index) => {
                            self.run_term_menu_row(profiles::TermMenuHit::Submenu(index))?;
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Hang the candidate window off `area`, which is in **window** pixels.
    ///
    /// Renderer pixels, winit `PhysicalPosition`, and a per-monitor-aware Win32
    /// client area all share the client-origin device-pixel axis. No
    /// screen-origin translation belongs here.
    ///
    /// A seat-origin one does — and it belongs to the *caller* now that there is
    /// more than one caller. The terminal's caret is computed by the frame
    /// machinery in the seat's own coordinates and is translated by
    /// [`window_ime_cursor_area`] where it is read (§4.1, one translation); the
    /// preview's is measured off the pane rectangle and is already the window's.
    /// Translating here would have applied the seat's origin to a rectangle that
    /// never had one.
    fn apply_ime_cursor_area(&mut self, area: ImeCursorArea, action: &'static str) {
        self.trace_ime_area(area, action);
        // An owner-thread door (`doors::ImeCaretArea`, whose station the meter enters). A refusal
        // keeps the area wanted, and the next turn tells it.
        let window = &self.window.window;
        let told = bt_platform::admission::admitted::<bt_platform::admission::doors::ImeCaretArea, _>(
            |token| {
                crate::owner_door::set_ime_cursor_area(
                    token,
                    window,
                    PhysicalPosition::new(area.x, area.y).into(),
                    PhysicalSize::new(area.width, area.height).into(),
                );
            },
        );
        if told.is_err() {
            let _ = self.window.ime_cursor.rearm();
        }
    }

    /// Stand the system caret at `area`'s top-left, in the same client device
    /// pixels `SetCaretPos` takes (T-CARET-EVERY-LAYOUT). Told only by
    /// [`Self::flush_ime_cursor_area`], from [`WindowRuntime::system_caret`].
    fn place_system_caret(&mut self, area: ImeCursorArea) {
        let system_caret = hang_watch::during(hang_watch::Station::ImeSystemCaret, || {
            self.trace_ime_line(|| {
                ime_outbound::caret_line("update", "cursor_area", Some((area.x, area.y)))
            });
            self.window.ime_system_caret.update(area.x, area.y)
        });
        if let Err(error) = system_caret {
            hang_watch::during(hang_watch::Station::DiagnosticWrite, || {
                crate::diagnostics::stderr_line(format!("system-caret update ignored: {error}"));
            });
        }
    }

    /// **The one road to [`Self::apply_ime_cursor_area`]** (ticket 63): the area
    /// wanted, told to the system only when it differs from the one last told and
    /// at most once per [`IME_CURSOR_AREA_INTERVAL`]; a held area is told when its
    /// deadline comes, which the turn folds into its wake-up.
    ///
    /// Called once at the turn's tail, after the last clock that can move a caret,
    /// and once from `Ime::Enabled`, so the input method has the area before the
    /// first pre-edit of a composition rather than a turn after it.
    ///
    /// **And the system caret's slot, after it** (T-CARET-EVERY-LAYOUT): on the same
    /// terms, in the order the one call made them before the two were split — the
    /// input method's forms, then the caret.
    pub(in crate::runtime) fn flush_ime_cursor_area(&mut self, now: Instant) {
        if let Some(area) = self.window.ime_cursor.take_due(now) {
            self.apply_ime_cursor_area(area, "flushed");
        }
        if let Some(area) = self.window.system_caret.take_due(now) {
            self.place_system_caret(area);
        }
    }

    /// **Say the caret's rectangle again, unchanged, because the window moved
    /// out from under the answer** (user report 2026-09-14; `docs/DESIGN.md`
    /// §13.16 ⑥).
    ///
    /// Everything this program computes for the input method is **window**
    /// pixels ([`Self::apply_ime_cursor_area`]), and that is the contract on
    /// both platforms. What the platform *stores* is not: AppKit's
    /// `firstRectForCharacterRange:` must answer in **screen** coordinates, so
    /// winit converts through the window at the moment it is asked
    /// (`convertRect:toView:nil` then `-[NSWindow convertRectToScreen:]`, which
    /// is right on any display), and `NSTextInputContext` then **caches** that
    /// answer. Apple's own instruction for the cache is
    /// `invalidateCharacterCoordinates`, and the one thing in this process that
    /// reaches it is `Window::set_ime_cursor_area` — which is called only when
    /// the *window-relative* rectangle changes.
    ///
    /// A window carried to a second display changes none of it. The prompt is
    /// still the same number of pixels from the same window's top-left, so the
    /// throttle drops the offer, the context is never invalidated, and the next
    /// composition is placed off the screen rectangle computed while the window
    /// was somewhere else — the candidate list stranded mid-window, which is the
    /// report. The correction is not arithmetic: the arithmetic was right both
    /// times. It is telling the platform to ask again.
    ///
    /// Not `reset`: that is a composition ending. This keeps the 60Hz cadence,
    /// so a drag across the seam costs the same as a caret moving. And, like every
    /// other offer since ticket 63, it only wants: the call is the turn's.
    pub(in crate::runtime) fn reoffer_ime_cursor_area(&mut self) {
        let Some(area) = self.window.ime_cursor.rearm() else {
            return;
        };
        // The caret is said again with the forms, as it was while the two were one
        // call: a composition's input method hears both after a move.
        let _ = self.window.system_caret.rearm();
        if ime_outbound::enabled() {
            self.trace_ime_area(area, "reoffer_wanted");
        }
    }

    pub(in crate::runtime) fn reset_cursor_blink(&mut self, now: Instant) -> bool {
        let changed = self.window.cursor_blink.reset(now, self.app.motion);
        self.window
            .renderer
            .set_cursor_blink_visible(self.window.cursor_blink.visible());
        changed
    }

    pub(in crate::runtime) fn advance_cursor_blink_if_due(&mut self, now: Instant) -> Result<()> {
        // **A caret that is not the keyboard's does not blink** (ruling
        // 2026-08-13). There is no phase to advance and therefore no frame owed
        // for one — which is also the literal "冻结" the report asked for, and
        // why this is a freeze rather than a paint: the loop stops waking twice
        // a second to redraw a caret nobody is typing at. Parked at its lit
        // phase, so the instant a shell has the keyboard back the caret is
        // *there* rather than half a beat away.
        if !self.keyboard_owner_is_a_shell() {
            self.window.cursor_blink.reset(now, self.app.motion);
            self.window
                .renderer
                .set_cursor_blink_visible(self.window.cursor_blink.visible());
            return Ok(());
        }
        if !self.window.cursor_blink.advance(now) {
            return Ok(());
        }
        self.window
            .renderer
            .set_cursor_blink_visible(self.window.cursor_blink.visible());
        // The phase it just changed lives in the renderer, not in the frame:
        // this is a present the caret owes, not a picture. Same road as the
        // strip's ring, and for the same reason.
        self.publish_chrome_frame(now)
    }

    /// **Every key this window is told about, and the one gate above the
    /// ladder** (§7.1.5, §7.54d).
    ///
    /// `is_synthetic` is winit's, and it is taken here rather than at the door
    /// so that there is one place in this window that says what a keystroke is.
    /// See [`input::is_a_keystroke`] for the two facts it answers with and for
    /// the summon that made the second of them visible: everything below this
    /// line — the hint card, the dialogs, the menus, the shortcut table and the
    /// child — is written for a key a hand pressed *at this window*, and a
    /// report of a key that was already down when the window arrived is not one.
    pub(crate) fn keyboard_input(&mut self, event: &Keystroke, is_synthetic: bool) -> Result<()> {
        if !input::is_a_keystroke(event.pressed, is_synthetic) {
            return Ok(());
        }
        // **A program that types for you is still typing** (T-REMOTE-INPUT-PACKET,
        // user report 2026-09-15: a sentence sent from an OPPO phone through
        // O+ Connect's phone keyboard never appeared in the pane).
        //
        // Such a program sends characters, not key presses, and the press winit
        // hands on for one carries the character in `text` and nothing in either
        // key field. Every rung below this line reads `logical_key` — the
        // encoder, the four one-line fields, the quick edit, the column — so the
        // character had no rung and was dropped. [`input::injected_logical_key`]
        // has the measurements and the whole argument; what matters here is
        // *where* it is applied.
        //
        // **On the event, once, above the ladder**, and not as a rung of its own.
        // A rung would have to be placed, and there is no placement that is
        // right: put it high and a character typed into the settings sheet stops
        // reaching the sheet, put it low and every field above has already
        // swallowed the press. Rewriting the key instead leaves the ladder
        // exactly as it is — one field to read, one modifier policy, one door to
        // the child — and the event arrives at whichever rung owns the keyboard
        // indistinguishable from the same character typed by a hand. That is
        // also what records it as typing: the encoder's own
        // `send_user_input(.., UserInputKind::Keyboard)` and the
        // `note_user_typing` above it, rather than a second road to the pipe with
        // a paste's bracketing or a provenance of its own.
        //
        // Below the gate, because a release needs no key: the `WM_KEYUP` half of
        // every injected character is one, and it has already returned.
        let injected = input::injected_logical_key(
            event.physical_key,
            &event.logical_key,
            event.text.as_deref(),
        )
        .map(|key| {
            let mut event = event.clone();
            event.logical_key = key;
            event
        });
        let event = injected.as_ref().unwrap_or(event);
        let now = Instant::now();
        // **The hint card is spent by the first key that is not a modifier**
        // (§7.1.5e′), and this is the top of the function for the one reason
        // that matters: every branch below it can return, and a card left
        // standing over the thing a chord just did is the failure this surface
        // exists to avoid. See [`Self::spend_key_hint`], which the wheel and the
        // mouse button read too; the exemption is here because this is the one
        // door at which a modifier can be the gesture.
        //
        // Repeats included: a held `j` in `vim` is a hand that is very much not
        // waiting to be told anything.
        if !shortcuts::is_a_bare_modifier(&event.logical_key) {
            self.spend_key_hint()?;
        }
        if self.reset_cursor_blink(now) {
            self.publish_frame(FrameTrigger {
                occurred_at: now,
                source: FrameSource::Keyboard,
            })?;
        }
        // Any keystroke dismisses the transient peek flyout (Esc included, per the peek verb
        // ruling) without consuming the key: typing means the user has moved on from hovering.
        self.dismiss_peek()?;

        // Esc unwinds one layer per press, top-most first, and a drag in flight
        // is the top-most layer there is: "Esc mid-drag means 'never mind', and
        // without this the drop still committed on pointerup" (mock-up 6045-6051).
        // It stands above even the modal, because a drag is a gesture the user is
        // in the middle of making and a dialog is one they have already opened.
        //
        // A resize is a drag for this purpose too, and it stands beside the tab
        // drag rather than below it: J122 rules the two mutually exclusive — one
        // gesture owns the pointer at a time — so the order between them is a
        // formality and only one of the two calls can ever answer `true`.
        // The glance card falls on Esc like every transient — but as a
        // *bystander*, not a rung of the ladder: the press is never consumed
        // here, so the same Esc still unwinds whatever the layers below owe it
        // and, with nothing above the shell open, still reaches the PTY
        // (ruling 2026-08-14: now that the card can hold the pointer, it needs
        // the retreat every hover surface has).
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && !event.repeat
            && self.hide_file_peek()
        {
            self.refresh_chrome();
            self.present_chrome_change()?;
        }
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && !event.repeat
            && (self.cancel_drag()? || self.cancel_divider_drag()?)
        {
            return Ok(());
        }
        // **The quit card owns the keyboard outright, in every window**, above
        // the gate for the reason it is drawn above it. Enter answers with the
        // focused button, which is `Cancel`, and Esc answers the same way — a
        // question about losing work can only be dismissed as "not that", and
        // this one is asked of the whole application, so no window may go on
        // taking keys while it stands.
        if self.app.quit.as_ref().is_some_and(quit::Quit::is_asking) {
            if !event.repeat {
                match &event.logical_key {
                    Key::Named(NamedKey::Enter) => {
                        self.answer_quit_card(quit::QUIT_FOCUSED_ANSWER)?;
                    }
                    Key::Named(NamedKey::Escape) => {
                        self.answer_quit_card(quit::QuitAnswer::Cancel)?;
                    }
                    _ => {}
                }
            }
            return Ok(());
        }
        // **The gate owns the keyboard outright**, above the settings dialog for
        // the reason it is drawn above it. Enter answers with the focused button,
        // which is `Cancel` — the answer that changes nothing — and Esc answers
        // the same way, because dismissing a question about losing work can only
        // ever mean "not that". Every other key is swallowed.
        if self.window.dirty_gate.is_open() {
            if !event.repeat {
                match &event.logical_key {
                    Key::Named(NamedKey::Enter) => {
                        self.answer_dirty_gate(restore::GATE_FOCUSED_ANSWER)?;
                    }
                    Key::Named(NamedKey::Escape) => {
                        self.answer_dirty_gate(restore::GateAnswer::Cancel)?;
                    }
                    _ => {}
                }
            }
            return Ok(());
        }
        // **The first-run card owns the keyboard**, in the order it is drawn,
        // and it is a form rather than a question — so it has a focus order and
        // not two verbs (§7.56).
        if self.window.first_run.is_open() {
            if !event.repeat {
                let shift = self.window.modifiers.shift_key();
                self.press_first_run_key(&event.logical_key, shift)?;
            }
            return Ok(());
        }
        // **The multi-line paste card owns the keyboard** (owner's ruling 2026-09-23: "While the
        // paste card is up, keys do not reach the shell: the card is modal and answers only
        // Enter, the Join key and Esc"). `Enter` runs the lines as today — the reader has just
        // read the count, and the informed Enter is the point (2026-09-22) — `Tab` joins them and
        // `Esc` cancels. Every other key is swallowed and the card stays up.
        //
        // Since the owner's ruling of 2026-09-23 it is a standard two-button dialog: `Tab` and
        // `Shift+Tab` move the focus, `Enter` activates the focused word, and the focus opens on
        // the default — `Join` for a block wrapped with the shell's continuation mark (0.4.4
        // ticket 45).
        if self.paste_card_seat().is_some() {
            if !event.repeat
                && let Some(focus) = self.paste_card_focus()
                && let Some(key) = paste_card_key(&event.logical_key, self.window.modifiers, focus)
            {
                self.press_paste_card_key(key)?;
            }
            return Ok(());
        }
        // **The update card owns the keyboard** (0.4.6 U-19), in the order it is drawn: under the
        // paste card and over the settings dialog. `Escape` is Later (§B) — on the download's card
        // that puts the card away and the download goes on (coordinator ruling 1). `Tab` lights
        // and moves the ring; `Enter` and `Space` press only the verb the ring stands on, because
        // the card rises by itself while the reader may be typing. Every other key is swallowed.
        if self.update_card_is_up() {
            if !event.repeat {
                self.press_update_card_key(&event.logical_key)?;
            }
            return Ok(());
        }
        // **The uninstaller's confirmation card owns the keyboard** (T-UNINSTALL-UX), over the
        // settings dialog it was raised from and under the update card, with the update card's
        // keys: `Escape` is Cancel, `Tab` lights and moves the ring, `Enter` and `Space` press only
        // the verb the ring stands on. Every other key is swallowed.
        if self.uninstall_card_is_up() {
            if !event.repeat {
                self.press_uninstall_card_key(&event.logical_key)?;
            }
            return Ok(());
        }
        // **The copy-back card owns the keyboard** (0.4.10 plan row 68d), in the order it is
        // drawn, with the update card's keys: `Escape` is Not now, `Tab` lights and moves the
        // ring, `Enter` and `Space` press only the verb the ring stands on — the card rises by
        // itself at the start, while the reader may be typing. Every other key is swallowed.
        if self.copy_back_card_is_up() {
            if !event.repeat {
                self.press_copy_back_card_key(&event.logical_key)?;
            }
            return Ok(());
        }
        // **A modal owns the keyboard, and now has somewhere to put it.** Esc
        // unwinds one layer per press (§7.1.5: the open picker first, then the
        // dialog), Tab and the arrows walk the dialog's own focus order, and
        // Enter or Space presses whatever the ring is on. Every *other* key is
        // still swallowed rather than typed into a terminal the user cannot see
        // — the guard is unchanged, it is only no longer the whole story.
        //
        // This sits above the IME branch on purpose — a composition that
        // outlived the dialog opening must not be able to reach the child
        // either. A surface here that takes text opts in through `ImeOwner`,
        // which is where that decision belongs: the dialog's text fields do, as
        // `ImeOwner::SettingsField` (T-SETTINGS-FIELDS-IME-POSITION).
        if self.settings_layout().is_some() {
            // **The recorder is above the focus walk, and it takes everything.**
            // A box that is listening for a chord cannot also be a dialog whose
            // Tab walks a focus order: `Ctrl+Shift+Tab` is a chord somebody may
            // well want, and a dialog that walked its own focus on the second
            // half of it would be a recorder that cannot record the one binding
            // it exists to change. Every key press reaches
            // `record_settings_key` while a capture is open, and Esc gets out.
            if self.window.settings.recording_row().is_some() {
                if event.repeat {
                    return Ok(());
                }
                return self.record_settings_key(event);
            }
            // **A field takes its own keys, and only its own** (§7.1.6c-6b).
            // Below `Escape`, which is the ladder's, and below the recorder,
            // which takes everything: `settings_key_of` maps `Escape` to its own
            // verdict and the walk below still owns `Tab`, so a caret in a box
            // can always be left.
            if !matches!(
                event.logical_key,
                Key::Named(NamedKey::Escape | NamedKey::Tab)
            ) && self.settings_field_key(event)?
            {
                return Ok(());
            }
            let key = settings_key_of(&event.logical_key, self.window.modifiers, event.repeat);
            // The walk visits what the layout drew: a button it did not place is not a stop.
            let placed = self
                .settings_layout()
                .map(|layout| layout.placed_profile_buttons())
                .unwrap_or_default();
            self.window.settings.note_placed(placed);
            let before = self.window.settings.category();
            let (rows, shortcuts, profile_lines, scheme_files, values) = self.settings_content();
            let content =
                self.settings_dialog(&rows, &shortcuts, &profile_lines, &scheme_files, &values);
            let verdict = self
                .window
                .settings
                .key(key, content, &self.settings_values());
            // Turning a page puts the reader at its top — the wheel's distance
            // belonged to the page they left. Read off the panel rather than
            // reported by the verdict, because the arrows turn pages as they
            // walk and a verdict that had to say so would be a second place the
            // rule is written.
            if self.window.settings.category() != before {
                self.window.settings_scroll = 0.0;
            }
            match verdict {
                settings::SettingsKeyVerdict::Inert => return Ok(()),
                settings::SettingsKeyVerdict::Moved => {}
                settings::SettingsKeyVerdict::Chose(
                    target @ (settings::SettingsTarget::RestoreRow(_)
                    | settings::SettingsTarget::RestoreAll),
                ) => {
                    self.apply_shortcut_edit(target)?;
                }
                settings::SettingsKeyVerdict::Chose(target) => {
                    self.apply_settings_choice(target)?;
                }
                settings::SettingsKeyVerdict::Adjusted(row, value) => {
                    self.apply_slider(row, value)?;
                }
                settings::SettingsKeyVerdict::Closed => {
                    self.settings_closed();
                    if let Some(position) = self.window.pointer_position {
                        self.update_chrome_hover(position)?;
                    }
                }
            }
            // **Scrolling follows the focus** (minimal movement): a row Tab
            // reached below the fold is brought into the content box, because a
            // ring drawn outside the box that clips it is a ring nobody sees.
            // Asked of a fresh layout, since the row that now has the focus may
            // be one this frame's scroll had cut off.
            if let (Some(focus), Some(layout)) =
                (self.window.settings.focus(), self.settings_layout())
            {
                let scrolled = layout.scroll_to_show(focus, self.window.settings_scroll);
                if scrolled != self.window.settings_scroll {
                    self.window.settings_scroll = scrolled;
                    // The stack moved under a stationary pointer, which is the
                    // wheel's own rule (`scroll_settings`) reached by the other
                    // door: the row now under the cursor is not the row that was.
                    if let Some(position) = self.window.pointer_position
                        && let Some(moved) = self.settings_layout()
                    {
                        let hover =
                            settings::hit(&moved, &self.settings_values(), position.x, position.y);
                        self.window.settings.set_hover(Some(hover));
                    }
                }
            }
            // **And the picker's own list follows the highlight** (§7.1.6c-5),
            // which is the same rule inside the second scrolling region: an
            // arrow that walks onto the ninth of thirty faces has to bring it
            // into a body that shows eight, or the keyboard would be moving a
            // selection nobody can see. Minimal movement again, so a highlight
            // already in view does not shift the list under it.
            //
            // **The verb at the foot is walked onto like any other row** (user
            // ruling 2026-08-19), so it is brought into view like any other row.
            // It is drawn after the last value, which is exactly where its index
            // is: a picker that let the arrows reach a door and then did not
            // show it would be a door nobody can find.
            match self.window.settings.focus() {
                Some(settings::SettingsTarget::Choice(_, index)) => {
                    self.show_settings_choice_at(index);
                }
                Some(
                    settings::SettingsTarget::MenuAction(row)
                    | settings::SettingsTarget::MenuItemEdit(row, _)
                    | settings::SettingsTarget::MenuItemDelete(row, _),
                ) => {
                    let at = match self.window.settings.focus() {
                        Some(settings::SettingsTarget::MenuAction(_)) => row.option_count(),
                        Some(
                            settings::SettingsTarget::MenuItemEdit(_, index)
                            | settings::SettingsTarget::MenuItemDelete(_, index),
                        ) => index,
                        _ => 0,
                    };
                    self.show_settings_choice_at(at);
                }
                _ => {}
            }
            if self.refresh_chrome() {
                self.present_chrome_change()?;
            }
            return Ok(());
        }
        // The tab-name editor owns the keyboard while it is open (J103;
        // `docs/DESIGN.md` §7.1.5 `InputOwner = Rename`). It sits directly under
        // the modal for the same reason the modal sits where it does — the thing
        // underneath is a terminal, and every key that escapes this branch is a
        // key typed into a shell the user is not looking at. Escape is consumed
        // here rather than falling through to §7.1.5's PTY pass-through, which
        // is exactly what that layering says: Esc reaches the child only when
        // the owner is the terminal.
        if self.window.rename.is_some() {
            // **A paste is asked of the clipboard lane, and only for the chord
            // that is one** (`clipboard_lane`): the read is a call into another
            // process, and a field that made it every keystroke would be paying
            // for a paste nobody asked for. The editor is not touched by the
            // chord itself; the line lands through the field's own insert door
            // on the turn the clipboard answers, if the editor is still open.
            if rename_pastes(&event.logical_key, self.window.modifiers) {
                return self.paste_into_field(crate::TextFieldSeat::TabName);
            }
            let mut clipboard = RenameClipboard { copied: None };
            let mut editor = self.window.rename.take().expect("the editor is open");
            let verdict = rename_key(
                &mut editor,
                &event.logical_key,
                self.window.modifiers,
                &mut clipboard,
            );
            self.window.rename = Some(editor);
            if let Some(copied) = clipboard.copied {
                // The same door every other copy in this window goes through, so
                // a name copied out of a rename box and a path copied off a tree
                // row reach the clipboard by one route — and a clipboard another
                // process is holding open is recoverable here for the reason it
                // is everywhere else.
                self.submit_clipboard_write(
                    copied,
                    "copy from the name editor",
                    crate::ClipboardWriteEffect::None,
                )
                .map(drop)?;
            }
            match verdict {
                RenameVerdict::Commit => self.finish_rename(RenameExit::Submit)?,
                RenameVerdict::Cancel => self.finish_rename(RenameExit::Discard)?,
                RenameVerdict::Held => {
                    // Typing reveals the caret, exactly as it does in the
                    // terminal — a caret that blinks out from under the letter
                    // you just typed reads as a dropped keystroke.
                    self.window.rename_blink.reset(now, self.app.motion);
                    self.refresh_chrome();
                    self.present_chrome_change()?;
                }
            }
            return Ok(());
        }
        // **A git context menu owns the keyboard on the file menu's own terms**
        // (v2 ④), and above it because it is the one popup here that can hold a
        // text field: the branch prompt takes every key, and a rung below the
        // file menu's would never see them.
        if self.window.git_menu.is_some() {
            self.git_menu_key(event)?;
            return Ok(());
        }
        // **The terminal's own menu owns the keyboard on the same terms**
        // (ticket #62), and here rather than lower for the reason the whole
        // ladder is ordered by: the thing underneath it is a *terminal*, and
        // every key that escapes this branch is a key typed into a shell whose
        // view is behind a menu.
        if self.window.term_menu.is_some() {
            self.term_menu_key(event)?;
            return Ok(());
        }
        // **The file menu owns the keyboard outright while it is up**, which the
        // two popups below it deliberately do not.
        //
        // Not an inconsistency — a difference in what the two were promised.
        // §7.1.3 rules the file row's menu "显式、可发现、**可键盘化**", and a
        // menu that can be walked has to be a menu that keeps the keys it walks
        // with: an Up that also scrolled the shell behind it would be a menu
        // borrowing the keyboard rather than holding it. The other two are
        // pointer surfaces with an Esc, and they are audited as such (they are
        // recorded in the block's own audit as still owing this).
        if self.window.file_menu.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if !event.repeat {
                        self.close_file_menu()?;
                    }
                }
                // Repeats are honoured on the travel keys and nowhere else, for
                // the reason the tree's own handler gives: holding an arrow down
                // is one continuous "further", and holding Enter is not one
                // continuous "again".
                Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::ArrowUp) => {
                    let forwards = matches!(event.logical_key, Key::Named(NamedKey::ArrowDown));
                    // **The rows this menu is actually showing** (user rulings
                    // 2026-08-24 and 2026-08-25): a folder's menu has no `Open`,
                    // a breadcrumb's has no `Reveal`, and the `…` chip's has
                    // nothing but places — so a walk over the vocabulary rather
                    // than over the subject's own list would offer a row nobody
                    // drew.
                    if let Some(menu) = self.window.file_menu.as_mut() {
                        // **And over the rows this menu's *host* can carry out**
                        // (review row D7): the keyboard walks the same list the
                        // paint drew, which is what stops an arrow key landing
                        // on a `Delete` a floating tree never offered.
                        let powers = file_menu_powers(menu.row.as_ref());
                        menu.hover =
                            profiles::file_menu_step(menu.subject, powers, menu.hover, forwards);
                    }
                    if self.refresh_overlay() {
                        self.present_chrome_change()?;
                    }
                }
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                    if !event.repeat
                        && let Some(row) =
                            self.window.file_menu.as_ref().and_then(|menu| menu.hover)
                    {
                        self.run_file_menu_row(row)?;
                    }
                }
                // Everything else is swallowed rather than passed down. With a
                // menu on screen there is nothing to type into — the same
                // sentence D49 makes about a focused column, and the same answer.
                _ => {}
            }
            return Ok(());
        }
        // **A recording's speed list owns the keyboard on the file menu's four
        // rules** (row 23): Esc puts it away, `↑`/`↓` walk its six rows and stop
        // at the ends, Enter or Space picks the lit one, and everything else is
        // swallowed — the player's own keys included, since the list is in front
        // of the recording they would reach.
        if self.popups_up().holds(Popup::VideoRate)
            && let Some(surface) = self.video_rate_menu_surface()
        {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if !event.repeat {
                        self.close_video_rate_menu()?;
                    }
                }
                Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::ArrowUp) => {
                    let forwards = matches!(event.logical_key, Key::Named(NamedKey::ArrowDown));
                    if let Some(seat) = self.window.video.get_mut(surface) {
                        seat.walk_rate_list(forwards);
                    }
                    if self.refresh_overlay() {
                        self.present_chrome_change()?;
                    }
                }
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                    if !event.repeat
                        && let Some(index) = self
                            .window
                            .video
                            .get(surface)
                            .and_then(|seat| seat.rate_list())
                            .and_then(|list| list.lit)
                    {
                        self.run_video_rate_row(index)?;
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        // The pane head's menu owns the keyboard on the same terms and by the
        // same four rules, plus the two its picker and its submenu add: `←→`
        // aim the picker's compass and open and shut the child, and Esc unwinds
        // one layer at a time rather than dismissing the whole menu from inside
        // the submenu.
        if self.window.pane_menu.is_some() {
            match &event.logical_key {
                Key::Named(NamedKey::Escape) => {
                    if !event.repeat {
                        // One press, one layer — §7.1.5's ladder read inside a
                        // single popup. A submenu is a surface you opened, and a
                        // key that closed both would make the child unclosable
                        // without also losing the parent.
                        self.window.chevrons.clear();
                        if !self.set_pane_submenu(None)? {
                            self.close_pane_menu()?;
                        }
                    }
                }
                // `→` on a heading opens its child, and `←` inside a child
                // shuts it. Both are guarded rather than unconditional, so an
                // arrow that means neither falls through to the walk below —
                // which is where `←` and `→` aim the picker's compass.
                Key::Named(NamedKey::ArrowRight)
                    if matches!(
                        self.window.pane_menu.as_ref().and_then(|menu| menu.hover),
                        Some(profiles::PaneMenuHover::Row(row)) if row.has_submenu()
                    ) =>
                {
                    let row = match self.window.pane_menu.as_ref().and_then(|menu| menu.hover) {
                        Some(profiles::PaneMenuHover::Row(row)) => Some(row),
                        _ => None,
                    };
                    self.set_pane_submenu(row)?;
                }
                Key::Named(NamedKey::ArrowLeft)
                    if matches!(
                        self.window.pane_menu.as_ref().and_then(|menu| menu.hover),
                        Some(profiles::PaneMenuHover::Submenu(_))
                    ) =>
                {
                    self.set_pane_submenu(None)?;
                }
                Key::Named(NamedKey::ArrowDown)
                | Key::Named(NamedKey::ArrowUp)
                | Key::Named(NamedKey::ArrowLeft)
                | Key::Named(NamedKey::ArrowRight) => {
                    let step = match event.logical_key {
                        Key::Named(NamedKey::ArrowDown) => profiles::MenuStep::Down,
                        Key::Named(NamedKey::ArrowUp) => profiles::MenuStep::Up,
                        Key::Named(NamedKey::ArrowLeft) => profiles::MenuStep::Left,
                        _ => profiles::MenuStep::Right,
                    };
                    // **How long the child is, and not how many profiles
                    // there are** (B9). The two were the same number while the
                    // profile list was the only child; a walk that clamped a
                    // window list against `profiles::count()` would step past
                    // its own last row.
                    let laid_out = self.pane_menu_layout();
                    let rows = laid_out
                        .as_ref()
                        .and_then(|layout| layout.submenu_rows().map(<[[f32; 4]]>::len))
                        .unwrap_or(0);
                    // **And which rows the parent is showing** (user ruling
                    // 2026-08-25) — read off the picture rather than off the
                    // enum, so the walk cannot stop on a `Move to window ▸` that
                    // this session has no second window for.
                    let shown: Vec<profiles::PaneMenuRow> = laid_out
                        .as_ref()
                        .map(|layout| layout.rows().to_vec())
                        .unwrap_or_default();
                    if let Some(menu) = self.window.pane_menu.as_mut()
                        && let Some(moved) =
                            profiles::PaneMenuHover::step(menu.hover, step, rows, &shown)
                    {
                        menu.hover = Some(moved);
                        menu.lit_by = profiles::LitBy::Keyboard;
                    }
                    // The keyboard's walk lights the same window the pointer's
                    // would (B9) — one aim, read off the highlight either hand
                    // moved.
                    let aim = match (
                        self.pane_menu_layout()
                            .and_then(|layout| layout.submenu_kind()),
                        self.window.pane_menu.as_ref().and_then(|menu| menu.hover),
                    ) {
                        (
                            Some(profiles::PaneMenuRow::MoveToWindow),
                            Some(profiles::PaneMenuHover::Submenu(at)),
                        ) => self.other_window_ids().get(at).copied(),
                        _ => None,
                    };
                    self.aim_at_window(aim);
                    if self.refresh_overlay() {
                        self.present_chrome_change()?;
                    }
                }
                Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                    if !event.repeat
                        && let Some(hover) =
                            self.window.pane_menu.as_ref().and_then(|menu| menu.hover)
                    {
                        match hover {
                            // The heading opens its child rather than running,
                            // which is what `→` does and what a click does.
                            profiles::PaneMenuHover::Row(row) if row.has_submenu() => {
                                self.set_pane_submenu(Some(row))?;
                            }
                            profiles::PaneMenuHover::Row(row) => {
                                self.run_pane_menu_row(profiles::PaneMenuHit::Row(row))?;
                            }
                            profiles::PaneMenuHover::Zone(zone) => {
                                self.run_pane_menu_row(profiles::PaneMenuHit::Zone(zone))?;
                            }
                            profiles::PaneMenuHover::Submenu(index) => {
                                self.run_pane_menu_row(profiles::PaneMenuHit::Submenu(index))?;
                            }
                        }
                    }
                }
                _ => {}
            }
            return Ok(());
        }
        // **A tab's own menu owns the keyboard on the same terms** (丙2), and on
        // the pane menu's rung because it is the same kind of surface: a popup
        // with a child, walked with the same four rules and unwound with the
        // same one-layer Esc. The two are never up together (E61: the opener
        // closes the others), so which of them is asked first is bookkeeping.
        if self.window.tab_menu.is_some() {
            self.tab_menu_key(event)?;
            return Ok(());
        }
        // **The palette's rung** (DESIGN.md §7.55). Above every other popup's,
        // and it is the only one of them that has to be: the rest answer four
        // keys and swallow the remainder, while this one is a text field — a
        // rung below the blanket swallow would be a box that cannot be typed
        // into, and a rung below the shortcut registry would be a box in which
        // `Ctrl+Shift+P` closes and reopens itself while a letter never
        // arrives.
        if self.window.palette.is_some() {
            self.palette_key(event)?;
            return Ok(());
        }
        // **The restore card owns the keyboard while it is up** (0.4.5 ticket 57; seen on the
        // clean VM on 2026-09-23, where `Ctrl+V` pasted into the shell under the card). It is a
        // question in the middle of the window, as the multi-line paste card is, and it is
        // answered the way that card is: its own keys answer it and every other key reaches
        // nothing — not the clipboard, not the shortcut table, not a composition, not the
        // encoder.
        //
        // `Enter` answers with the button it opened focused (*Restore*). Esc puts the card away
        // **unanswered** (`consumes_escape`, coordinator's decision 2026-09-25): no answer is
        // recorded, so the question's tabs fold back into `lastSession` (§7.1.4) and the next
        // launch asks again — "Enter restores, Esc declines for now".
        //
        // **Here, and not beside the paste card above the settings dialog**, in the order the
        // surfaces are drawn: the settings sheet takes the card's place in the modal chain, and the
        // menus, the tab-name box and the palette are drawn over it. The card swallows every key
        // and every press (owner's ruling 2026-09-25), so none of them is opened *through* it; one
        // that is up anyway — opened by a door the card does not stand in, such as the macOS menu
        // bar's Settings — is the surface on top and answers its own keys on the rungs above.
        // Every rung below this one is the window's or the shell's.
        if self.restore_card_is_up() {
            if !event.repeat {
                match &event.logical_key {
                    Key::Named(NamedKey::Enter) => {
                        self.answer_restore_prompt(restore::FOCUSED_ANSWER)?;
                    }
                    Key::Named(NamedKey::Escape)
                        if self.window.restore_prompt.consumes_escape() =>
                    {
                        self.window.restore_prompt.close();
                        if self.refresh_chrome() {
                            self.present_chrome_change()?;
                        }
                    }
                    _ => {}
                }
            }
            return Ok(());
        }
        // **The download sheet's rung** (§7.7 ④, W2 slice ④). Above the pane
        // menu and below the modals, which is where the ruling puts it: 「Esc 梯
        // 子里排在 pane 菜单之上,顶层优先」. It is the one failure card with a
        // way out, and the reason is that there is a page under it to come back
        // to — the other four *are* the seat, and dismissing one of those would
        // leave the black hole a hidden WebView draws.
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && !event.repeat
            && self.dismiss_web_sheet()?
        {
            return Ok(());
        }
        // **The ⌄ menu's browser profile list is the keyboard's too** (Codex review of
        // T-05-BROWSER-PROFILES, P2): `→` puts it out, `↓`/`↑` and `Enter` move in it and
        // choose, `←`/`Esc` take it in — asked before the rung below, so the first `Esc` takes
        // the list in and the second the menu. Every other key goes on down the ladder.
        if self.preview_profiles_key(&event.logical_key)? {
            return Ok(());
        }
        // A popup is not a modal, so it owns exactly one key: the one that puts
        // it away. Everything else is still the terminal's.
        // The preview's switcher is asked **before** the file menu's own rung
        // above and before these two, which is P66's layering read off the
        // mock-up's Esc chain: `#pv-menu` sits at position four, above
        // `#term-menu`, `#file-menu` and `#root-menu`. One press unwinds one
        // layer, and the topmost menu is the one that goes.
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && !event.repeat
            && (self.close_preview_menu()?
                || self.close_profile_menu()?
                || self.close_root_menu()?)
        {
            // Esc is a hand saying "no", which is the one input that must not be
            // undone by a clock: a gate left armed would re-open under a pointer
            // that has not moved, which is the version of a hover menu that
            // cannot be dismissed at all.
            self.window.chevrons.clear();
            return Ok(());
        }
        // **The float's rung of §7.1.5's ladder**: 进行中的拖拽/divider → Menu →
        // Dialog → pinned 浮窗 → owner=Terminal 时透传 PTY. Every layer above it
        // has already answered and returned; below it the key belongs to the
        // shell, so this is the last surface entitled to take an Escape before a
        // running program does.
        //
        // It closes a *transient* peek too, and G87 is why that is one branch and
        // not two: `dismiss` takes the armed intent with it, so an Escape pressed
        // while a hover was still maturing does not close the peek and then watch
        // it reopen 180ms later under a pointer that never moved.
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && !event.repeat
            && self.dismiss_top_float()?
        {
            return Ok(());
        }
        // **The search capsule's rung of §7.1.5's ladder** (B83), and the
        // mock-up's own chain puts it exactly here: `… pv-float, flyout, SEARCH,
        // focus-mode`. Its comment gives the argument in one line — *"the search
        // capsule sits inside a pane, so floats and flyouts above it close
        // first"* — and below it there is nothing but the pane, which is why
        // this is the last surface entitled to take an Escape before a running
        // program does.
        //
        // It answers **whether or not the caret is in the field**. A capsule
        // that could only be dismissed after clicking back into it would be a
        // surface with a mode nobody can see; B81's second stance — search open,
        // hands back on the terminal — still has an Escape that means "put it
        // away".
        // **A question strip's field holding the keyboard** (`card_ask`, 0.5.0
        // T-05-MCP-PANE-TOOLS) gives it back, above the capsule: the person clicked into it last,
        // and the keys are its own. Its line stays; the next `Escape` puts the question away.
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && !event.repeat
            && crate::question_card::QuestionFieldHold::holds(self.window.question_field.as_ref())
        {
            if let Some(hold) = self.window.question_field.as_mut() {
                hold.holds_keyboard = false;
            }
            if self.refresh_overlay() {
                self.present_chrome_change()?;
            }
            return Ok(());
        }
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && !event.repeat
            && self.close_search()?
        {
            return Ok(());
        }
        // **And one rung below the capsule, the integration notice**
        // (7.1.6j). Below it and not above, because the two are separated by
        // exactly the thing this ladder is ordered by: the capsule is an
        // instrument the reader asked for seconds ago and the strip is one they
        // did not ask for at all, so the press that means "put this away"
        // reaches the asked-for one first.
        //
        // It closes the strip on the **focused** pane and answers nothing. A
        // reader who dismisses it has said "not now" about this pane, so the
        // next PowerShell they open is offered again — `Don't show again` is the
        // press that ends the asking, and it is a word on the strip rather than
        // a key, because a setting is not something a key at a `vim` prompt may
        // write.
        if matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && !event.repeat
            && self.focused_pane_wears_notice()
        {
            self.close_pane_notice(NoticeHost::Seat(self.focused_leaf))?;
            return Ok(());
        }
        // **The ladder ends there** (user ruling 2026-08-20). Focus
        // mode used to hold one more rung below it, and the ruling took that rung
        // out: 「它是设置里的一个设置，怎么这么容易就退出」. Every rung above is a
        // transient that appeared in the last few seconds; the mode is a line in
        // `Appearance` that somebody may have been living in for a week, and it
        // is not something a key pressed at a `vim` prompt should be able to
        // knock over. So an Escape inside focus mode means what it means outside
        // it, all the way down to the `0x1b` the shell gets.

        // A non-empty winit Preedit is the composition authority. Editing/navigation keys are
        // intentionally left to the IME here even if it also exposes a physical named key; no PTY
        // byte may escape this branch and regress M0-beta's composition isolation.
        if self.window.preedit.is_some()
            && input::is_ime_owned_key(&event.logical_key, self.window.modifiers)
        {
            return Ok(());
        }
        // The terminal's copy and paste, **unless the quick edit has the
        // keyboard**. Those two are the one part of the editor's vocabulary that
        // is claimed this far up the ladder, so the exemption has to be made
        // here rather than in the branch below it: without it, Ctrl+V typed into
        // a file would go to a shell the user is not looking at, which is the
        // exact failure `InputOwner` exists to prevent.
        let editing = self.preview_edit_focus().is_some();
        if !editing
            && input::should_copy_selection(
                &event.logical_key,
                self.window.modifiers,
                self.focused()
                    .is_some_and(|leaf| leaf.terminal_model().view_selection().is_some()),
            )
        {
            if !event.repeat {
                self.copy_selection()?;
            }
            return Ok(());
        }
        // **A paste goes where the keyboard is** (B-AUDIT-046 RT-1): into the
        // text field that holds it — the find bar, the graph's search — and to
        // the terminal only when no field does. It used to fork on the quick
        // edit alone, so `Ctrl+V` typed into either field was written into the
        // shell standing behind it while the field stayed empty. The question is
        // the Edit menu's own ([`menubar::paste_seat`]), read off the one ladder.
        if input::is_paste_shortcut(&event.logical_key, self.window.modifiers) {
            match menubar::paste_seat(self.clipboard_focus()) {
                menubar::ClipboardSeat::Field(field) => {
                    if !event.repeat {
                        self.paste_into_field(field)?;
                    }
                    return Ok(());
                }
                menubar::ClipboardSeat::Terminal => {
                    if !event.repeat {
                        self.paste_from_clipboard()?;
                    }
                    return Ok(());
                }
                // The quick edit's own rung below takes its paste.
                menubar::ClipboardSeat::PreviewDocument => {}
                // Something other than the shell holds the keyboard — a card, a
                // popup, a files column, a read-only preview — and a paste is
                // typing, so it reaches no shell behind it (census #22).
                menubar::ClipboardSeat::Nobody => return Ok(()),
            }
        }
        // The scaffold that used to stand here — `Ctrl+Alt+Shift+P`, a dev chord
        // that opened and closed the preview seat so its ruled address could be
        // felt before anything could really open one — is gone (N25). Every real
        // verb exists now: Enter and double-click on a file row, the row's
        // context menu, a drag to a pane's edge or centre, a click on an inline
        // image, and the pane's own `×` to close it. A chord that duplicated
        // them would be a second way to reach a state, and it wore Alt at that,
        // which is the AltGr ground the shortcut audit rules out of bounds.
        //
        // The shortcut registry (P2-7), above the PTY encoder because that is what
        // "we claim this chord" means: the table is consulted before any key is
        // encoded, and a chord that is in it never reaches the child. Only chords
        // in the table are taken — `Shortcuts::lookup` matches modifiers exactly,
        // so ordinary typing, the `Ctrl+letter` control codes no row holds and
        // the AltGr family all fall straight through to the encoder below. A row
        // that holds one takes it (0.4.4 ticket 04), and says `shell` for it.
        //
        // **The table asked is the effective one** (2026-08-17): defaults with
        // `keybindings.json` laid over them. Dispatch reads one table and the
        // settings page edits that same table, which is what keeps a chord a
        // user just recorded from taking a restart to arrive.
        if let Some(action) = self.app.shortcuts.lookup(
            &event.logical_key,
            &event.key_without_modifiers(),
            self.window.modifiers,
            self.shortcut_focus(),
        ) {
            if !event.repeat {
                self.run_shortcut(action)?;
            }
            return Ok(());
        }
        // **The transcript's own keys, and only a transcript has them**
        // (§7.1.6h). `Shift+PageUp`, `Ctrl+Home` and `Ctrl+End` all steer a
        // projection over a shell's scrollback; a folder tab has neither, so the
        // whole ladder is skipped and the keys fall through to whatever is below
        // — which is where a column's own keyboard already lives.
        if let Some(leaf) = self.focused()
            && !leaf.terminal_model().terminal_modes().alternate_screen
        {
            let page = leaf.proposed_grid().rows.get() as i32;
            match &event.logical_key {
                Key::Named(NamedKey::PageUp) if self.window.modifiers == ModifiersState::SHIFT => {
                    return self.scroll_view(page);
                }
                Key::Named(NamedKey::PageDown)
                    if self.window.modifiers == ModifiersState::SHIFT =>
                {
                    return self.scroll_view(-page);
                }
                Key::Named(NamedKey::Home) if self.window.modifiers == ModifiersState::CONTROL => {
                    self.shell_pane_mut().view.projection.scroll_to_top();
                    self.woke_terminal_thumb(self.focused_leaf)?;
                    return self.publish_interaction_frame();
                }
                Key::Named(NamedKey::End) if self.window.modifiers == ModifiersState::CONTROL => {
                    self.shell_pane_mut().view.projection.scroll_to_bottom();
                    self.woke_terminal_thumb(self.focused_leaf)?;
                    return self.publish_interaction_frame();
                }
                _ => {}
            }
        } else if matches!(&event.logical_key, Key::Named(NamedKey::End))
            && self.window.modifiers == ModifiersState::CONTROL
            && self
                .focused_pane()
                .is_some_and(|leaf| leaf.view.projection.is_scrolled())
        {
            // The application's own jump-to-bottom binding: also return the projection-local
            // overflow review to rest so both scroll layers land at the bottom together. The
            // bytes still reach the application below.
            self.shell_pane_mut().view.projection.scroll_to_bottom();
            self.publish_interaction_frame()?;
        }

        // **An open picker owns the keyboard the way it owns the next click.**
        // The mock-up says it in as many words, in a guard of its own above the
        // one that types: "an open menu owns the keyboard … typing must not land
        // in the terminal behind it" (line 6188), and it returns for
        // `profile-menu` before a single character is delivered.
        //
        // It sits *here* — under the shortcut registry and over the encoder — and
        // that placement is the whole of the rule. A popup is not a modal, so it
        // does not swallow the window's own chords: `Ctrl+Shift+N` is not typing
        // into a hidden terminal, it is a verb, and the settings dialog above is
        // the thing that takes everything. What this stops is a keystroke the
        // user aimed at a menu they can see going into a shell they cannot,
        // which is a keystroke you only find out about later.
        //
        // Esc has already been answered above, where it puts the picker away.
        //
        // **Every popup, and the list is the declaration's** (2026-08-25). This
        // rung used to name two of them — the profile picker and the preview
        // switcher — with the four menus that answer keys of their own having
        // already returned above. That left the files column's root menu and the
        // commit graph's branch filter on no rung at all, while
        // `KeyboardOwner::menu_or_dialog` counted all eight: with either of
        // those open the window said the keyboard had left every shell, so the
        // caret went steady and faded and its clock stopped, and the keystroke
        // went to the shell anyway. One question, asked once — see [`PopupsUp`].
        if popup_takes_the_key(self.popups_up()).is_some() {
            return Ok(());
        }
        // **`InputOwner::FilesTree`** (§7.1.5, D47) — the last layer above the
        // encoder, and the one that finally gives that enum member a body.
        //
        // It sits *here*, under every popup and over the encoder, and the
        // placement is the rule: a column holding the keyboard is not a modal,
        // so the window's own chords, the terminal's copy and a terminal's
        // `Shift+PageUp` all keep working over the top of it — none of those is
        // typing. A paste is typing, and it was answered at the clipboard rung
        // above: with the column holding the keyboard it reaches nobody
        // ([`menubar::paste_seat`]). What it stops is everything that *is* typing,
        // which is the mock-up's `/* files pane focused: nothing to type into */`
        // (6199) and the reason Esc is answered inside rather than encoded: with
        // this owner, Esc is how you give the keyboard back, and it must never
        // reach a child (§7.1.5's layering says so in as many words).
        //
        // **And which of the column's two pages answers is decided here too**
        // (焦点跟随可见视图, 2026-08-19): the rung lends the keyboard to a
        // *column*, and [`Self::files_column_key`] hands it to whichever body
        // that column has on the glass. It used to hand every key to the tree,
        // which meant a column standing on its Git page walked a list nobody
        // could see.
        if let Some(seat) = self.files_keyboard_seat()
            && self.files_column_key(seat, event)?
        {
            return Ok(());
        }
        // **`InputOwner::PreviewEdit`** (§7.1.5), beside the tree's rung and for
        // the same reasons: under every popup, so the window's own chords still
        // work over a file being edited; over the encoder, so not one character
        // typed into that file reaches the shell behind it. It answers Esc for
        // itself, which is how the keyboard is given back.
        if self.preview_key(event)? {
            return Ok(());
        }
        // **The search capsule's field** (§7.1.5d), on the identical terms and
        // in this family rather than up with the popups. B69 states the half it
        // claims — *"search keys are the search box's; the terminal must not
        // hear them"* — and the placement states the half it does not: a field
        // holding the keyboard is not a modal, so `Ctrl+Shift+N` still opens a
        // tab over the top of it and `Shift+PageUp` still scrolls the pane it is
        // standing on. Only typing is taken.
        //
        // Its Escape was answered far above, at the ladder's own rung for it.
        if self.search_field_key(event)? {
            return Ok(());
        }
        // **A question strip's field**, on the capsule's terms: it holds the keyboard only after
        // the person clicked into it, and then every key is its own. Its Escape was answered above.
        if self.question_field_key(event)? {
            return Ok(());
        }
        // A tab with no shell has no cursor mode and, one line down, nowhere for
        // the bytes to go — so the keystroke is simply not turned into any
        // (§7.1.6h). Declined here rather than at the write, so that a folder tab
        // never reaches the "typing into the stand-in shell is what makes it
        // yours" bookkeeping in `send_user_input`.
        //
        // **The key encoding the program asked for is read here too, the way DECCKM
        // always was** (T-KEYBOARD-PROTOCOL, design note §2.3): one read of the
        // session-owned terminal state this thread already holds, at the moment of the
        // key — no door, no lock, no wait. The same read carries whether ConPTY has
        // win32-input-mode set (T-KEYBOARD-RECORDS, §7.3 gate 1), and the pane's own record of
        // which ConPTY it runs on.
        let Some((application_cursor_mode, keyboard, conpty)) = self.focused().map(|leaf| {
            (
                leaf.terminal_model().application_cursor_mode(),
                leaf.terminal_model().terminal_modes().keyboard,
                // Which pseudoconsole the pane runs on, fixed when it was spawned: records go
                // only to the ConPTY Folio ships. A pane with no ConPTY behind it writes none.
                leaf.shell_conpty_kind(),
            )
        }) else {
            return Ok(());
        };
        let shifted_character = if keyboard.kitty == 0
            && keyboard.modify_other_keys != bt_term::ModifyOtherKeys::Off
            && self.window.modifiers.shift_key()
            && let Key::Unidentified(NativeKey::Windows(virtual_key)) = &event.logical_key
        {
            bt_platform::active_keyboard_layout().map_or(
                input::ShiftedCharacter::Unavailable,
                |layout| {
                    self.app
                        .layout_tables
                        .shifted_character(layout, *virtual_key)
                },
            )
        } else {
            input::ShiftedCharacter::Known(None)
        };
        let Some(bytes) = input::keyboard_bytes(
            &event.logical_key,
            &event.key_without_modifiers(),
            event.location,
            // Option-as-text's one exception: Option+Backspace keeps its Alt (owner ruling
            // 2026-10-09).
            input::encoder_modifiers(
                &event.logical_key,
                self.window.modifiers,
                self.window.modifiers_held,
            ),
            application_cursor_mode,
            keyboard,
            // What a win32-input-mode record is built from (T-KEYBOARD-RECORDS): where the key
            // is, what the system typed for it, and the installed layout's virtual key; and what
            // the layout types on the key with Shift, for a protocol's Ctrl+Shift+Alt chord that
            // arrived with no character (T-KEYBOARD-CTRLALT).
            input::KeyOrigin {
                platform: bt_platform::host_platform(),
                physical_key: event.physical_key,
                text_with_all_modifiers: event.text_with_all_modifiers(),
                virtual_key_of_scan_code: bt_platform::virtual_key_of_scan_code,
                virtual_key_is_dead: bt_platform::virtual_key_is_dead,
                shifted_character,
                conpty,
            },
        ) else {
            return Ok(());
        };
        // **回答才消费** (§7.1.5b P1-8, widened by the ruling of 2026-08-25). The event that gives
        // up a place is a user action put into the session that took it, so it is read here — at
        // the door that knows what kind of gesture this is, and not from anything downstream:
        // `send_user_input` is handed a byte string and cannot tell an answer from a paste that
        // happens to end in a newline.
        //
        // **Every key, not `Enter` alone.** Answering a permission prompt in Claude Code is `1`,
        // `y`, `Esc` or `↓`, and a door that only heard `Enter` left the badge lit for a person who
        // had already replied.
        self.answer_attention(self.focused_leaf, UserInputKind::Keyboard);
        // Review row R1-24 — see `Runtime::note_user_typing`.
        self.note_user_typing(self.focused_leaf);
        self.send_user_input(
            &bytes,
            "write keyboard input to PTY",
            UserInputKind::Keyboard,
        )
    }

    /// A composition — or a paste, which arrives as one committed run — with the
    /// name editor holding the keyboard.
    ///
    /// The editor's two doors: a pre-edit is drawn at its caret and is not in
    /// the text, and a commit is an ordinary insert that replaces the
    /// selection. Typing reveals the caret, exactly as it does in the terminal.
    pub(crate) fn rename_ime(&mut self, event: &Ime) -> Result<()> {
        let Some(mut editor) = self.window.rename.take() else {
            return Ok(());
        };
        match event {
            Ime::Preedit(text, _) => editor.field.set_preedit(text),
            Ime::Commit(text) => editor.insert(text),
            Ime::Enabled | Ime::Disabled => {}
        }
        self.window.rename = Some(editor);
        self.window
            .rename_blink
            .reset(Instant::now(), self.app.motion);
        self.refresh_chrome();
        self.present_chrome_change()
    }

    /// **Every surface whose rung in [`Runtime::keyboard_input`] stands above
    /// the clipboard's**, asked as one question (T-MAC-EDIT-CLIPBOARD).
    ///
    /// Five cards, the modal, the restore card (0.4.5 ticket 57), the name editor
    /// and the five popups that own the keyboard outright. It is also the question
    /// the terminal's clipboard door asks before it reads the clipboard
    /// ([`Self::paste_from_clipboard_into`]), so a paste reached by a pointer — the
    /// terminal menu's *Paste* — defers to the same list the keystroke does. None of them is an oversight to be filled in later: a
    /// `Cmd+V` typed in any one of these states does not reach a shell either,
    /// so a *menu* row that did would be the leak the ladder refuses arriving by
    /// a second door.
    ///
    /// The three menus that are **not** here — the profile, root and preview
    /// switchers, and the graph's branch filter — are not an omission either.
    /// "A popup is not a modal, so it owns exactly one key: the one that puts it
    /// away", and the ladder duly lets a copy past them to the pane underneath.
    /// A paste is the one clipboard verb that is typing, and it asks the
    /// keyboard's owner as well ([`menubar::paste_seat`]): with one of these up
    /// the owner is not the shell, so a paste reaches nobody (census #22).
    pub(crate) fn a_surface_above_the_clipboard_rung_holds_the_keyboard(&mut self) -> bool {
        self.app.quit.as_ref().is_some_and(quit::Quit::is_asking)
            || self.window.dirty_gate.is_open()
            || self.window.first_run.is_open()
            || self.paste_card_seat().is_some()
            || self.update_card_is_up()
            || self.copy_back_card_is_up()
            || self.settings_layout().is_some()
            || self.restore_card_is_up()
            || self.window.rename.is_some()
            || self.window.git_menu.is_some()
            || self.window.term_menu.is_some()
            || self.window.file_menu.is_some()
            || self.window.pane_menu.is_some()
            || self.window.tab_menu.is_some()
            || self.window.palette.is_some()
    }

    fn emit_ime_observation(&self, reason: &str, facts: ime_report::NativeFacts) {
        let line = self.window.ime_report.line(
            reason,
            ime_report::now_ms(),
            self.keyboard_owner_is_a_shell(),
            !self.window.web.is_empty(),
            facts,
        );
        let line = format!("{line} window={:?}", self.window.window.id());
        self.window.window.note(&line);
        ime_report::TRACE.line(|| line);
    }

    pub(crate) fn write_ime_observation(&self, reason: &str) {
        self.emit_ime_observation(reason, ime_native_facts(&self.window.window));
    }

    pub(crate) fn observe_ime_key(&mut self, event: &Keystroke, is_synthetic: bool) {
        if !self.window.ime_report.has_first_key() {
            self.window.ime_report.first_key(ime_report::now_ms());
            self.window
                .ime_report
                .trace_order(self.window.window.id(), "first-key");
        }
        // Releases do not break a run of presses. No native read, clock read,
        // allocation, or logging on ordinary keys after the first one.
        if !input::is_a_keystroke(event.pressed, is_synthetic)
            || !self.window.ime_report.watching_keys()
        {
            return;
        }
        let modifiers = self.window.modifiers;
        let latin = !modifiers.control_key()
            && !modifiers.alt_key()
            && !modifiers.super_key()
            && ime_report::printable_latin(event.text.as_deref());
        let terminal = self.keyboard_owner_is_a_shell();
        if self.window.ime_report.key(terminal, latin)
            && self.window.ime_report.may_probe(ime_report::now_ms())
        {
            // Only the threshold candidate refreshes native facts, and no
            // oftener than the report's own interval. In particular an
            // English-mode reading at focus is not reused.
            let facts = ime_native_facts(&self.window.window);
            if self.window.ime_report.confirm(facts) {
                self.emit_ime_observation("plain-text", facts);
            }
        }
    }

    /// **The "composition bracket is broken" line this event writes**, or none:
    /// [`ime_report::Report::pairing`]'s line with the window it was seen on.
    /// The window's native facts are read through [`ime_native_facts`] only when
    /// a line will be written, at most [`ime_report::PAIRING_LINES_MAX`] times
    /// in the life of the window.
    fn ime_bracket_line(
        &mut self,
        kind: ime_report::ImeKind,
        preedit_bytes: usize,
    ) -> Option<String> {
        let window = &self.window.window;
        let line = self
            .window
            .ime_report
            .pairing(kind, preedit_bytes, || ime_native_facts(window))?;
        Some(format!("{line} window={:?}", window.id()))
    }

    /// A composition event, routed by [`ime_owner`].
    ///
    /// `Enabled`/`Disabled` are the IME's own bookkeeping and belong to the
    /// window rather than to any surface in it, so they pass every rung: the
    /// state they set has to stay consistent for whoever owns the keyboard when
    /// the composition next starts. `Preedit` and `Commit` are text, and text
    /// goes exactly where [`Self::keyboard_owner`] says the keyboard is.
    pub(crate) fn ime_input(&mut self, mut event: Ime) -> Result<()> {
        let answered = self.route_ime_input(&event);
        // **The event's text is overwritten on every way out** (Codex second pass of T-05-11b,
        // P1): delivered, discarded as a composition the keyboard has left, or answered by no
        // surface — a pre-edit or a commit may be a password typed into the mail form. A
        // surface that keeps the text keeps a copy of its own.
        if let Ime::Preedit(text, _) | Ime::Commit(text) = &mut event {
            text_field::wipe_string(text);
        }
        answered
    }

    /// [`Self::ime_input`]'s routing, over the event it owns.
    fn route_ime_input(&mut self, event: &Ime) -> Result<()> {
        let kind = match event {
            Ime::Enabled => ime_report::ImeKind::Enabled,
            Ime::Preedit(..) => ime_report::ImeKind::Preedit,
            Ime::Commit(_) => ime_report::ImeKind::Commit,
            Ime::Disabled => ime_report::ImeKind::Disabled,
        };
        self.window.ime_report.ime(kind, ime_report::now_ms());
        let preedit_bytes = match event {
            Ime::Preedit(text, _) => text.len(),
            _ => 0,
        };
        if let Some(line) = self.ime_bracket_line(kind, preedit_bytes) {
            self.window.window.note(&line);
            ime_report::TRACE.line(|| line);
        }
        if matches!(event, Ime::Enabled) {
            self.window
                .ime_report
                .trace_order(self.window.window.id(), "enabled");
        }
        // **Diagnostic scaffolding: write every IME event to a file.** Off
        // unless `BT_IME_TRACE` names a path; then each event lands as one
        // line with its instant. It exists for the same reason
        // `BT_CHROME_DUMP` does — a caret standing in the wrong place cannot be
        // grepped, and the question "did the IME say that, or did we" has to
        // be answered from what the IME actually said. Written before any
        // routing so a swallowed event is still on the record.
        hang_watch::during(hang_watch::Station::ImeTrace, || {
            self.trace_ime_input(event);
        });
        let composing = matches!(event, Ime::Preedit(..) | Ime::Commit(_));
        // **Which rung this composition was started in**, written above every
        // one of them so that the answer is the same one that routes the letters
        // below (§7.1.5a″). A commit is the end of a composition and an empty
        // pre-edit is a cancelled one, so both put it out; `Enabled`/`Disabled`
        // are the window's own bookkeeping and are answered in their own arms.
        if composing {
            // **A composition the keyboard has left is settled before this event
            // is judged** (plan row 118, ruling R1). The pass tail asks the same
            // question, but a turn answers a whole batch of events: a press that
            // moves the keyboard and the next pre-edit can arrive in one batch,
            // and then this event would be the first to see the move — and an
            // `Opens` would adopt the new field for letters begun in the old one.
            // The event that finds the composition outlived is that composition
            // going on, so it is not answered: an honoured cancel has already
            // taken it from the input method, and a refused one re-homes on its
            // next pre-edit (bound ① on [`composition_ruling`]).
            let carried_over = self.settle_composition_owner_as("ime_input")?;
            if !carried_over {
                self.window.composing = match event {
                    Ime::Preedit(text, _) if !text.is_empty() => {
                        Some(ime_owner(self.keyboard_owner()))
                    }
                    _ => None,
                };
            }
            // **§7.1.5a″ — and the letters have to belong to *this* field**
            // (review 2026-09-17 P2). Above the ladder and not inside one of its
            // arms, because the ladder is *routing*: it answers where text goes
            // now, which is exactly the question a composition that has outlived
            // its field must not be allowed to ask. Every crossing is the same
            // crossing — one terminal to another, a terminal to a page, a page
            // to a terminal, a palette to anything — so one rule stands in front
            // of all of them. See [`composition_ruling`].
            let here = self.composition_origin_now();
            if let Some(what) = composing_event_of(event) {
                let ruling = composition_ruling(&self.window.composing_in, &here, what);
                // An event that found its composition outlived is discarded
                // whatever the ruling would have said, and the trace records
                // what is done with it. A discarded pre-edit with letters in it
                // adopts nothing: the composition still names the field it began
                // in, so a refused cancel's result is refused when it comes. A
                // discarded ending moves on as any ending does.
                let ruling = if carried_over {
                    CompositionRuling {
                        deliver: false,
                        next: if what == ComposingEvent::Opens {
                            ComposingAfter::Unchanged
                        } else {
                            ruling.next
                        },
                    }
                } else {
                    ruling
                };
                self.trace_ime_ruling(event, &here, ruling);
                let held = std::mem::take(&mut self.window.composing_in);
                self.window.composing_in = held.after(ruling.next, &here);
                if !ruling.deliver {
                    return Ok(());
                }
            }
            match ime_owner(self.keyboard_owner()) {
                // The name editor, through the same two doors every other field
                // in this window uses: a pre-edit is **drawn at its caret and is
                // not in the text**, and a commit is an ordinary insert that
                // replaces the selection — so "typing over the opening selection
                // replaces it" is one rule rather than one rule per input method.
                //
                // **The pre-edit is drawn now** (0.3). It was thrown away for as
                // long as this editor had nowhere to put one: the composition
                // lived in no field and the candidate window was placed from the
                // terminal's caret, so a name typed with an IME appeared one
                // committed syllable at a time with nothing on the glass in
                // between. `TextField` holds it out of the buffer, which is what
                // makes drawing it safe — an Escape that cancels a composition
                // leaves the name exactly as it was, with nothing to un-type.
                ImeOwner::Rename => {
                    self.rename_ime(event)?;
                    return Ok(());
                }
                // With a modal or a popup up the terminal is not who is being
                // typed at, and a commit is a keystroke that took a longer road.
                ImeOwner::Modal => return Ok(()),
                // **Swallowed, and that is the point.** A column has nothing to
                // type into — but the reason this rung exists is not what it
                // gains, it is what it stops: without it a composition made over
                // a file tree lands in whatever shell is behind the tree.
                ImeOwner::FilesTree => return Ok(()),
                // The search field, through the same two doors the editor uses:
                // a pre-edit is drawn at its caret and is not in the text, and a
                // commit is an ordinary insert that replaces the selection.
                ImeOwner::GraphSearch => {
                    self.graph_search_ime(event)?;
                    return Ok(());
                }
                // The branch prompt inside a git context menu, through the same
                // two doors: a pre-edit is drawn at its caret and is not in the
                // text, and a commit is an ordinary insert.
                ImeOwner::GitPrompt => {
                    self.git_prompt_ime(event)?;
                    return Ok(());
                }
                ImeOwner::Preview => {
                    self.preview_ime(event)?;
                    return Ok(());
                }
                // The search capsule, through the same two doors: a pre-edit is
                // drawn at its caret and is not in the text, a commit is an
                // ordinary insert that replaces the selection — and a committed
                // character re-asks the search, exactly as a typed one does.
                ImeOwner::Search => {
                    self.search_ime(event)?;
                    return Ok(());
                }
                // A question strip's field, through the same two doors.
                ImeOwner::QuestionField => {
                    self.question_ime(event)?;
                    return Ok(());
                }
                // The palette's field, through the same two doors: a pre-edit
                // is drawn at its caret and is **not** in the query, and a
                // commit is an ordinary insert that asks the list again.
                ImeOwner::Palette => {
                    self.palette_ime(event)?;
                    return Ok(());
                }
                // A text field of the settings dialog, through the same two doors: a
                // pre-edit is drawn at its caret and is not in the text, and a commit is
                // an ordinary insert, written through as a typed character is
                // (T-SETTINGS-FIELDS-IME-POSITION).
                ImeOwner::SettingsField => {
                    self.settings_field_ime(event)?;
                    return Ok(());
                }
                ImeOwner::Shell => {}
            }
            self.reset_cursor_blink(Instant::now());
        }
        match event {
            Ime::Enabled => {
                self.window.ime_active = true;
                // **`composing_in` is deliberately untouched** (review
                // 2026-09-17 P2, round 3). A composition context opening is a
                // notice, not a composition ending — and the order that makes
                // that load-bearing is a real one: a refused cancel, then
                // `Disabled`, then `Enabled` (winit re-enables results on
                // `WM_IME_STARTCOMPOSITION`), then the method's own clearing
                // pre-edit, then its commit. Clearing here would hand that
                // commit to whichever field the keyboard had moved to.
                self.window.ime_cursor.reset();
                self.publish_frame(FrameTrigger {
                    occurred_at: Instant::now(),
                    source: FrameSource::Expose,
                })?;
                // **Told now, not at the turn's tail** (ticket 63). winit sends
                // `Enabled` from inside `WM_IME_STARTCOMPOSITION`, before the
                // first `WM_IME_COMPOSITION`; an area told here is the one the
                // input method opens its candidate list at. The frame above
                // wanted the grid's caret; a field's is asked for here.
                self.offer_ime_caret(None);
                self.flush_ime_cursor_area(Instant::now());
                Ok(())
            }
            Ime::Preedit(text, cursor_range) => {
                // A collapsed range is the caret; an open one is the IME's
                // target clause and not a caret at all — see
                // [`preedit_caret_byte`]. Target-clause styling is still
                // outside scope; the caret simply stops standing on it.
                self.window.preedit = (!text.is_empty()).then(|| Preedit {
                    text: text.clone(),
                    cursor_byte: preedit_caret_byte(*cursor_range),
                });
                self.publish_frame(FrameTrigger {
                    occurred_at: Instant::now(),
                    source: FrameSource::Keyboard,
                })
            }
            Ime::Commit(text) => {
                self.window.preedit = None;
                self.return_to_live_for_input();
                self.pending_keyboard_at = Some(Instant::now());
                // A commit is what you typed, so it answers (`attention` plan §10.3.2 row 2). A
                // *preedit* is not: it puts no byte in the pipe and never reaches this arm at all,
                // which is what keeps "IME counts" from being read as "mid-composition counts".
                self.answer_attention(self.focused_leaf, UserInputKind::Ime);
                // Review row R1-24 — a commit is what the reader typed.
                self.note_user_typing(self.focused_leaf);
                // IMM32 also emits this commit when focus/layout changes mid-composition. M0-beta
                // deliberately accepts it exactly like Windows Terminal: every commit reaches PTY.
                // No pane, nowhere for the bytes to go: nothing is written, as before.
                self.focused().map_or(Ok(()), |leaf| {
                    leaf.write_person_input(
                        &ime_commit_bytes(text),
                        "write IME UTF-8 commit to PTY",
                    )
                })?;
                self.publish_frame(FrameTrigger {
                    occurred_at: Instant::now(),
                    source: FrameSource::Keyboard,
                })
            }
            Ime::Disabled => {
                let drawn_in_the_preview =
                    self.window.preedit.is_some() && self.preview_edit_focus().is_some();
                self.window.preedit = None;
                self.window.composing = None;
                // And `composing_in` is not cleared here either, for the reason
                // `Enabled` gives one arm up: this is the method telling us it
                // has ended a composition, which is precisely what a method that
                // refused the cancel says before sending the commit anyway.
                self.window.ime_active = false;
                self.window.ime_cursor.reset();
                // The system caret stays: it is the keyboard owner's, not the
                // composition's (T-CARET-EVERY-LAYOUT), and `offer_ime_caret`
                // takes it down when no text owner holds the keyboard.
                // A composition taken away must stop being *drawn* where it was
                // drawn. The grid is repainted by the frame below, but the
                // preview paints from the same field on its own pass and would
                // otherwise keep the letters on screen until something else
                // moved. Asked, rather than done unconditionally, because this
                // arrives on every blur and a chrome rebuild is not free.
                if drawn_in_the_preview {
                    self.repaint_preview()?;
                }
                self.publish_frame(FrameTrigger {
                    occurred_at: Instant::now(),
                    source: FrameSource::Expose,
                })
            }
        }
    }

    /// **The keyboard has moved; a composition does not follow it** (user report
    /// 2026-09-12; `docs/DESIGN.md` §7.1.5a″).
    ///
    /// Called at the tail of every pass, beside [`Self::offer_ime_caret`] and
    /// for that function's own stated reason: "every owner change" needs no list
    /// of the ways the keyboard moves if the question is asked where every one
    /// of them has already happened. A palette closing, a name box committing, a
    /// capsule going away, a press landing in another pane, a tab switch and a
    /// float closing are all one fact by the time this runs — the rung holding
    /// the keyboard is not the rung the letters were typed into.
    ///
    /// **And between two instances of one rung** (plan row 118). Two shells are
    /// both [`ImeOwner::Shell`], two pages both `Preview`, two graphs' search
    /// fields both `GraphSearch`, two name boxes both `Rename`, two fields of the
    /// settings dialog both `SettingsField`: a click on another tab, a press in
    /// another page, a press on a page's address row while a name box is open
    /// and `Tab` in the dialog all leave the rung where it was, and the kinds
    /// alone let the composition carry on into the new field and commit there.
    /// So the question is asked of the **origin** the composition recorded
    /// ([`CompositionOrigin`], which names the instance) against the origin
    /// the keyboard is at now — one rule for every rung, keyed on what the
    /// window already uses to tell its instances apart. Row 98's clause for the
    /// settings dialog (T-SETTINGS-FIELDS-IME-POSITION, review F1) and the
    /// cancel `take_keyboard_into` used to send for two panes are both cases of
    /// it, and both are gone: the pane door was not the only road a shell
    /// changes by — a tab switch and a shell that exits move it too.
    ///
    /// **Asked twice, by one function**: here at the pass tail, and at the head
    /// of [`Self::ime_input`] before an event is judged, because a turn answers a
    /// batch of events and the move and the next pre-edit can share one.
    ///
    /// Costs nothing on the passes where nothing is being composed, which is all
    /// of them but the ones a reader is typing Chinese on.
    pub(crate) fn settle_composition_owner(&mut self) -> Result<()> {
        self.settle_composition_owner_as("settle_composition_owner")
            .map(|_| ())
    }

    /// [`Self::settle_composition_owner`], told who is asking, and answering
    /// whether it cancelled.
    fn settle_composition_owner_as(&mut self, reason: &'static str) -> Result<bool> {
        let Some(started_in) = self.window.composing else {
            return Ok(false);
        };
        let here = self.composition_origin_now();
        let live = self.window.composing_in.origin();
        if !composition_outlived_its_field(live, &here) {
            return Ok(false);
        }
        self.window.composing = None;
        self.cancel_composition(started_in, reason)?;
        Ok(true)
    }

    /// Whether the focused pane has a strip up — the Esc ladder's question. **A grant strip
    /// counts** (0.5.0 T-05-CARD, packet Q2): `Escape` puts the card away, the request keeps
    /// waiting and the asker hears nothing. It is the one key the strip answers; every other key,
    /// `Enter` first, goes on to the shell as if the strip were not there. **The strip that only says
    /// the agent is waiting does not count**: every question on it was put away already, so the
    /// next `Escape` is the shell's (the fix round of 2026-12-04).
    fn focused_pane_wears_notice(&self) -> bool {
        self.notice_on(NoticeHost::Seat(self.focused_leaf))
            .is_some()
            || self
                .window
                .grant_strips
                .get(&self.focused_leaf)
                .is_some_and(|strip| !strip.put_away)
            || self
                .window
                .question_strips
                .get(&self.focused_leaf)
                .is_some_and(|strip| !strip.put_away)
    }

    /// One key press into whichever of the editor's fields has the focus, and
    /// whether it was the field's.
    ///
    /// **Above the dialog's own focus walk and below its Esc**, which is where a
    /// text control belongs in a ladder: while the caret is in a box the letters
    /// are the box's, but `Tab` still walks and `Esc` still climbs a rung, so
    /// nothing in the dialog becomes unreachable from a field. It is the shape
    /// `search_field_key` already has one surface over, and the arrows are the
    /// field's for the reason a focused slider's are the slider's — you are
    /// *inside* a control.
    ///
    /// Every edit is written straight through to the table
    /// ([`Self::write_editor_field`]), because this dialog has no commit: what
    /// you typed is what is stored, at the keystroke.
    fn settings_field_key(&mut self, event: &Keystroke) -> Result<bool> {
        use text_field::TextMove;
        let Some(target) = self.window.settings.focus() else {
            return Ok(false);
        };
        if self.window.settings.menu().is_some() || self.window.settings.row_menu().is_some() {
            return Ok(false);
        }
        // **Asked of the panel and not of the editor** (§7.54e ⑤): the summoned
        // terminal's startup command is a field on an ordinary page, and what a
        // typed key does to a field must not depend on which page it is on. One
        // handler, one set of rules about `Home`, `Ctrl+A` and a paste with a
        // newline in it.
        if self.window.settings.text_field(target).is_none() {
            return Ok(false);
        }
        // **The clipboard's chord is a paste into this field**, by the window's
        // own predicate — `Shift+Insert` included — and through the one door
        // every field's paste goes through (B-AUDIT-046 RT-1).
        if input::is_paste_shortcut(&event.logical_key, self.window.modifiers) {
            if !event.repeat {
                self.paste_into_field(TextFieldSeat::Settings)?;
            }
            return Ok(true);
        }
        let shift = self.window.modifiers.shift_key();
        // The application's modifier — see `search_field_key`'s note (M1-7).
        let control = input::is_command_chord(self.window.modifiers);
        let Some(field) = self.window.settings.text_field_mut(target) else {
            return Ok(false);
        };
        let mut edited = false;
        match &event.logical_key {
            // **Enter writes and keeps the focus** (plan §3.5). The write has
            // already happened — every change went through on its own keystroke
            // — so what is left is that the key belongs to the field and must
            // not fall through to the focus walk's `activate`.
            Key::Named(NamedKey::Enter) => {}
            Key::Named(NamedKey::Backspace) => edited = field.backspace(),
            Key::Named(NamedKey::Delete) => edited = field.delete(),
            Key::Named(NamedKey::ArrowLeft) => field.step(
                if control {
                    TextMove::WordLeft
                } else {
                    TextMove::Left
                },
                shift,
            ),
            Key::Named(NamedKey::ArrowRight) => field.step(
                if control {
                    TextMove::WordRight
                } else {
                    TextMove::Right
                },
                shift,
            ),
            Key::Named(NamedKey::Home) => field.step(TextMove::Home, shift),
            Key::Named(NamedKey::End) => field.step(TextMove::End, shift),
            // Text, and therefore behind the guard the arm at the bottom of this
            // match is behind (M1-7).
            Key::Named(NamedKey::Space) if input::types_a_character(self.window.modifiers) => {
                field.insert(" ");
                edited = true;
            }
            Key::Character(letter) if control => {
                if matches!(letter.as_str(), "a" | "A") {
                    field.select_all();
                }
            }
            // Whatever the keyboard produced, which is the layout's answer and
            // not this build's: a French `é` arrives here as its character. A
            // composed commit does **not** — winit answers `WM_IME_COMPOSITION`
            // itself, so no `WM_CHAR` follows, and the text reaches this window
            // only as `Ime::Commit`, which `ImeOwner::SettingsField` routes into
            // the same field (`Runtime::settings_field_ime`;
            // T-SETTINGS-FIELDS-IME-POSITION).
            //
            // **Unless a chord produced it** (M1-7, X-3 §4 ③). This arm is the
            // one that takes *every* key the arms above did not, so it is the one
            // that typed a `c` into the profile's path field when somebody
            // pressed `Cmd+C` over it. The modifier that is not this platform's
            // application modifier reaches here — a `Win` chord on this machine,
            // a `Ctrl` chord on a Mac — and it is not text either.
            _ if input::types_a_character(self.window.modifiers) => {
                let Some(text) = event.text.as_ref() else {
                    return Ok(false);
                };
                // Overwritten once the field has it: the field may be the mail form's password
                // (0.5.0 T-05-CONNECTOR-ACCOUNTS).
                let mut text: String = text.chars().filter(|glyph| !glyph.is_control()).collect();
                if text.is_empty() {
                    return Ok(false);
                }
                edited = field.insert(&text);
                text_field::wipe_string(&mut text);
            }
            // A chord this field has no verb for. Swallowed, as every key is
            // while the caret is in a field of this dialog.
            _ => {}
        }
        if edited {
            self.write_editor_field(target)?;
        }
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// One press, while a shortcut row is listening.
    ///
    /// **The judging happens in `shortcuts.rs`, the state machine in
    /// `settings.rs`, and the two are joined here** — which is what keeps the
    /// recorder and a hand-edited `keybindings.json` answering to one rule:
    /// [`shortcuts::Shortcuts::verdict_for`] is the same call
    /// `apply_overrides` makes at the file's door.
    ///
    /// The chord is built from `key_without_modifiers` and not from the produced
    /// logical key (Q6), so what comes back is the glyph printed on the key that
    /// was pressed rather than the one Shift made of it — which is what makes
    /// the caps the panel draws afterwards the caps on the user's own board.
    fn record_settings_key(&mut self, event: &Keystroke) -> Result<()> {
        let Some(row) = self.window.settings.recording_row() else {
            return Ok(());
        };
        let base = event.key_without_modifiers();
        let input = match shortcuts::classify_recording(&base, self.window.modifiers) {
            shortcuts::RecordedKey::Modifier => settings::RecordInput::Modifier {
                caps: shortcuts::live_caps(self.window.modifiers),
            },
            shortcuts::RecordedKey::Cancel => settings::RecordInput::Cancel,
            shortcuts::RecordedKey::Unbind => settings::RecordInput::Unbind,
            shortcuts::RecordedKey::Confirm => settings::RecordInput::Confirm,
            shortcuts::RecordedKey::Unusable => settings::RecordInput::Unusable,
            shortcuts::RecordedKey::Chord(chord) => {
                let lines = self.app.shortcuts.editor_rows();
                let id = lines
                    .get(row)
                    .and_then(|line| line.ids.first().copied())
                    .unwrap_or_default();
                let verdict = self.app.shortcuts.verdict_for(id, &chord);
                // **A conflict is the one refusal with a way out** (user ruling
                // 2026-08-26). It arrives as its own input carrying the id of
                // the row that has the chord, because the sentence beside it is
                // an offer and the state machine has to be able to act on the
                // offer without reading the sentence back.
                match (verdict.holder(), verdict.swap_offer()) {
                    (Some(holder), Some(hint)) => settings::RecordInput::Conflict {
                        caps: shortcuts::chord_caps(&chord),
                        chord,
                        holder: holder.to_owned(),
                        hint,
                    },
                    _ => {
                        let refusal = match verdict {
                            shortcuts::ChordVerdict::Free => None,
                            refused => Some(refused.hint().into_owned()),
                        };
                        settings::RecordInput::Candidate {
                            caps: shortcuts::chord_caps(&chord),
                            chord,
                            refusal,
                        }
                    }
                }
            }
        };
        match self.window.settings.record(input) {
            settings::RecordVerdict::Moved | settings::RecordVerdict::Ended => {}
            settings::RecordVerdict::Commit(index, chord) => {
                let lines = self.app.shortcuts.editor_rows();
                if let Some(line) = lines.get(index)
                    && let Some(id) = line.ids.first()
                {
                    self.app.shortcuts.set(id, chord);
                    self.store_keybindings();
                }
                let (rows, shortcuts, profile_lines, scheme_files, values) =
                    self.settings_content();
                let content =
                    self.settings_dialog(&rows, &shortcuts, &profile_lines, &scheme_files, &values);
                self.window.settings.keep_focus_reachable(content);
            }
            settings::RecordVerdict::Swap {
                row: index,
                chord,
                take_from,
            } => {
                let lines = self.app.shortcuts.editor_rows();
                if let Some(line) = lines.get(index)
                    && let Some(id) = line.ids.first()
                {
                    self.app.shortcuts.take_chord_from(&take_from, id, chord);
                    self.store_keybindings();
                }
                let (rows, shortcuts, profile_lines, scheme_files, values) =
                    self.settings_content();
                let content =
                    self.settings_dialog(&rows, &shortcuts, &profile_lines, &scheme_files, &values);
                self.window.settings.keep_focus_reachable(content);
            }
        }
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Split the focused terminal pane, seating a second shell beside it.
    ///
    /// The creation entry U12 was missing. Two things happen together and must:
    /// the tree gains a Terminal leaf, and that leaf gains a shell. A seat with
    /// no session is a black rectangle nothing will ever draw into, and a
    /// session with no seat is a process nobody can see or reach — so the solver
    /// is asked first, and if it refuses the split for want of room, nothing at
    /// all is spawned.
    ///
    /// I88's rule for a new tab, read for a new pane: the arriving shell opens
    /// where the pane it was split from is standing, by that pane's own OSC 7
    /// report. A pane whose shell has never named a directory hands over
    /// nothing, and the new shell starts where it always did.
    fn split_focused_terminal(&mut self, dir: Axis) -> Result<()> {
        self.split_terminal_seat(self.focused_leaf, dir)
    }

    /// **Which field the keyboard is in, named down to the instance**
    /// (§7.1.5a″; review 2026-09-17 P2).
    ///
    /// [`Self::keyboard_owner`] read one grain finer. The ladder it goes through
    /// is `ime_owner`'s own, unchanged and not copied — this only attaches the
    /// id that tells one instance of a rung from the next, because "the field
    /// this composition began in" is a question two terminals and two preview
    /// surfaces can answer differently while `ImeOwner` cannot.
    ///
    /// Asked twice per composition event, and that is deliberate: once to record
    /// where a composition begins, and once, later, to ask whether the letters
    /// are still that field's. Both readings are of this same function, so they
    /// cannot disagree for a reason that is not about the window.
    fn composition_origin_now(&self) -> CompositionOrigin {
        match ime_owner(self.keyboard_owner()) {
            ImeOwner::Rename => CompositionOrigin::Rename(
                self.window
                    .rename
                    .as_ref()
                    .map(|editor| editor.subject.clone()),
            ),
            ImeOwner::GraphSearch => {
                CompositionOrigin::GraphSearch(self.preview_keyboard_surface())
            }
            ImeOwner::GitPrompt => CompositionOrigin::GitPrompt,
            ImeOwner::Palette => CompositionOrigin::Palette,
            ImeOwner::SettingsField => CompositionOrigin::Settings(self.window.settings.focus()),
            ImeOwner::Modal => CompositionOrigin::Modal,
            // By the whole leaf: a seat number repeats in every tab.
            ImeOwner::FilesTree => CompositionOrigin::FilesTree(
                self.files_keyboard_seat().map(|seat| self.leaf_here(seat)),
            ),
            ImeOwner::Preview => CompositionOrigin::Preview(self.preview_keyboard_surface()),
            ImeOwner::Search => CompositionOrigin::Search(
                self.window.search.seat().map(|seat| self.leaf_here(seat)),
            ),
            ImeOwner::QuestionField => CompositionOrigin::QuestionField(
                self.window
                    .question_field
                    .as_ref()
                    .map(|hold| hold.operation),
            ),
            ImeOwner::Shell => CompositionOrigin::Shell(self.paste_target(self.focused_leaf)),
        }
    }

    /// Door 2's verb: one chord, both directions, because the mode is one bit.
    fn toggle_focus_mode(&mut self) -> Result<()> {
        self.set_focus_mode(!self.window.focus_mode)
    }

    /// **`Ctrl+Shift+L` — the address of this tab, from anywhere in the window**
    /// (§7.7 ⑨, Claude 定 2026-08-24).
    ///
    /// [`Self::open_web_address`] with the one assumption it is allowed to make
    /// taken away. `Ctrl+L` is in force only over a page, so it may ask for the
    /// focused page and stop when there is none; this chord answers with the
    /// hands on a shell, where "there is none" is the ordinary case and the only
    /// useful answer is to make one.
    ///
    /// The fork is the whole function, and both arms end in the same place —
    /// [`Self::open_web_address_on`] — because a caret in an address is one verb
    /// and a second seeding of the same field is how the two doors onto it would
    /// come to disagree.
    fn open_address_here(&mut self) -> Result<()> {
        // The field that is open leaves first, by its own rules, so the question
        // below is asked of the tab as it stands rather than as it stood: a
        // press that takes back a blank page has to find the tab without one.
        self.finish_rename(RenameExit::Blur)?;
        match self.page_on_the_landing_pane() {
            Some(seat) => {
                let leaf = self.leaf_here(seat);
                self.open_web_address_on(leaf)
            }
            None => self.mint_a_blank_page_and_open_its_address(),
        }
    }

    pub(super) fn trace_ime_owner(&self, keyboard: KeyboardOwner) {
        if !enabled() {
            return;
        }
        let owner = ime_owner(keyboard);
        let cause = match owner {
            ImeOwner::Modal if self.app.quit.as_ref().is_some_and(quit::Quit::is_asking) => {
                "quit_dialog"
            }
            ImeOwner::Modal if self.window.dirty_gate.is_open() => "dirty_gate",
            ImeOwner::Modal if self.window.first_run.is_open() => "first_run",
            ImeOwner::Modal if self.paste_card_seat().is_some() => "paste_card",
            ImeOwner::Modal if self.update_card_is_up() => "update_card",
            ImeOwner::Modal if self.copy_back_card_is_up() => "copy_back_card",
            ImeOwner::Modal if self.window.settings.is_open() => "settings",
            ImeOwner::Modal => match popup_takes_the_key(self.popups_up()) {
                Some(Popup::Profile) => "profile_popup",
                Some(Popup::Root) => "root_popup",
                Some(Popup::File) => "file_popup",
                Some(Popup::Pane) => "pane_popup",
                Some(Popup::GraphFilter) => "graph_filter_popup",
                Some(Popup::Preview) => "preview_popup",
                Some(Popup::GitMenu) => "git_popup",
                Some(Popup::TermMenu) => "terminal_popup",
                Some(Popup::Tab) => "tab_popup",
                Some(Popup::Palette) => "palette_popup",
                Some(Popup::VideoRate) => "video_rate_popup",
                // Under every popup, as its rung is (0.4.5 ticket 57).
                None if self.restore_card_is_up() => "restore_card",
                None => "modal",
            },
            ImeOwner::Rename => "rename",
            ImeOwner::GraphSearch => "graph_search",
            ImeOwner::GitPrompt => "git_prompt",
            ImeOwner::Preview => "preview",
            ImeOwner::Search => "search",
            ImeOwner::QuestionField => "question_field",
            ImeOwner::Palette => "palette",
            ImeOwner::SettingsField => "settings_field",
            ImeOwner::FilesTree => "files_tree",
            ImeOwner::Shell => "shell",
        };
        let last = self.window.ime_outbound.owner.replace(Some((owner, cause)));
        if last.map(|v| v.0) != Some(owner) {
            self.trace_ime_line(|| owner_line(last, owner, cause));
        }
    }

    pub(super) fn trace_ime_line(&self, message: impl FnOnce() -> String) {
        line(|| {
            format!(
                "window={} {}",
                u64::from(self.window.window.id()),
                message()
            )
        });
    }

    pub(super) fn trace_ime_input(&self, event: &Ime) {
        if !enabled() {
            return;
        }
        if matches!(event, Ime::Commit(_) | Ime::Disabled)
            || matches!(event, Ime::Preedit(text, _) if text.is_empty())
        {
            self.window.ime_outbound.draw.set(None);
        }
        self.trace_ime_line(|| input_line(event));
    }

    pub(super) fn trace_ime_ruling(
        &self,
        event: &Ime,
        here: &CompositionOrigin,
        ruling: CompositionRuling,
    ) {
        self.trace_ime_line(|| ruling_line(event, &self.window.composing_in, here, ruling));
    }

    pub(crate) fn trace_ime_cancel(
        &self,
        owner: ImeOwner,
        reason: &'static str,
        result: Option<bool>,
    ) {
        if !enabled() {
            return;
        }
        if result.is_none() {
            self.window.ime_outbound.draw.set(None);
        }
        self.trace_ime_line(|| cancel_line(owner, reason, result));
    }

    pub(super) fn trace_ime_area(&self, area: ImeCursorArea, action: &'static str) {
        self.trace_ime_line(|| area_line(area, action));
    }

    pub(super) fn trace_ime_frame(&self, frame: &ViewportFrame, written: bool) {
        // Called only on the enabled path, before the unchanged-frame early return.
        let Some(preedit) = self.window.preedit.as_ref().filter(|p| !p.text.is_empty()) else {
            self.window.ime_outbound.draw.set(None);
            return;
        };
        // The focused pane's frame, at that pane's own metrics (ticket 37).
        let Some(metrics) = self.focused_pane().map(|leaf| leaf.view.metrics) else {
            return;
        };
        let area = terminal_ime_cursor_area(&self.window.renderer, metrics, frame);
        let reason = draw_reason(
            ime_owner(self.keyboard_owner()) == ImeOwner::Shell,
            frame.cursor_in_view,
            area.width != 0 && area.height != 0,
            written,
        );
        if changed(&self.window.ime_outbound.draw, Some(reason)) {
            self.trace_ime_line(|| {
                draw_line(
                    reason,
                    DrawFacts {
                        bytes: preedit.text.len(),
                        visible: frame.cursor.visible,
                        row: frame.cursor.row,
                        column: frame.cursor.column,
                        alt: frame_is_alternate_screen(frame),
                        area,
                    },
                )
            });
        }
    }

    pub(crate) fn destroy_ime_caret(&mut self, reason: &'static str) {
        self.trace_ime_line(|| caret_line("destroy", reason, None));
        self.window.ime_system_caret.destroy();
    }

    /// Take up the stored answer about the Option key, which is the half of
    /// [`Self::apply_option_sends_alt`] every window has to do for itself.
    pub(crate) fn adopt_option_as_alt(&mut self) {
        let option_sends_alt = self.app.settings_store.loaded().option_sends_alt;
        set_option_as_alt(&self.window.window, option_sends_alt);
        // **Struck against what is held, not against what was left standing.**
        // Reading the effective state back through the same door would be a
        // one-way street: the `Alt` this line takes out while the setting is off
        // is gone, so switching the setting back on under a hand that is still
        // holding `Option` could not put it back until the next report. The
        // reported state is the one thing here that is not a consequence of the
        // setting, which is what makes it the right thing to recompute from.
        self.window.modifiers = input::effective_modifiers(
            self.window.modifiers_held,
            option_sends_alt,
            bt_platform::host_platform(),
        );
    }
}

/// The ladder, as a function of who holds the keyboard.
#[must_use]
pub(crate) fn ime_owner(owner: KeyboardOwner) -> ImeOwner {
    if owner.rename {
        ImeOwner::Rename
    } else if owner.git_prompt {
        ImeOwner::GitPrompt
    } else if owner.palette {
        ImeOwner::Palette
    } else if owner.settings_field {
        ImeOwner::SettingsField
    } else if owner.menu_or_dialog {
        ImeOwner::Modal
    } else if owner.files_tree {
        ImeOwner::FilesTree
    } else if owner.graph_search {
        ImeOwner::GraphSearch
    } else if owner.preview {
        ImeOwner::Preview
    } else if owner.question_field {
        ImeOwner::QuestionField
    } else if owner.search {
        ImeOwner::Search
    } else {
        ImeOwner::Shell
    }
}

/// **The popup a keystroke belongs to instead of the shell**, if one is up.
///
/// The key ladder's question and [`KeyboardOwner::menu_or_dialog`]'s question
/// are the same question, so they are one function — the shape
/// [`keyboard_owner_is_a_shell`] and [`ime_owner`] already share, for the same
/// stated reason: the day the two disagree is the day a caret blinks in a shell
/// that is not receiving the characters, or stands frozen over one that is.
pub(crate) fn popup_takes_the_key(popups: PopupsUp) -> Option<Popup> {
    popups.any()
}

pub(crate) fn window_ime_cursor_area(seat: SeatViewport, area: ImeCursorArea) -> ImeCursorArea {
    ImeCursorArea {
        x: area.x.saturating_add_unsigned(seat.x),
        y: area.y.saturating_add_unsigned(seat.y),
        ..area
    }
}

/// The terminal caret the input method is told, in the window's pixels: the composed frame's cursor
/// cell measured by the glass at the focused pane's own `metrics` (ticket 37), carried from the
/// glass's seat to the window's axis. The one measurement both the IME offer and its `IME_DRAW`
/// trace make.
pub(crate) fn terminal_ime_cursor_area<G: Glass>(
    glass: &G,
    metrics: bt_render::CellMetrics,
    frame: &ViewportFrame,
) -> ImeCursorArea {
    window_ime_cursor_area(glass.seat_viewport(), glass.ime_cursor_area(metrics, frame))
}

/// **The only keys the card answers** — a standard two-button dialog (owner's ruling
/// 2026-09-23, superseding the 2026-09-22 "`Tab` = Join"): `Tab` and `Shift+Tab` move the focus
/// between the two words (with two words, both directions wrap to the other one), `Enter`
/// activates the word that has the focus, and `Esc` cancels. Everything else — a letter, a chord,
/// `Ctrl+V` again, a modified `Enter` — is `None`, reaches nothing, and leaves the card up.
pub(crate) fn paste_card_key(
    key: &Key,
    modifiers: ModifiersState,
    focus: PasteAnswer,
) -> Option<PasteCardKey> {
    let other = match focus {
        PasteAnswer::RunLineByLine => PasteAnswer::Join,
        PasteAnswer::Join | PasteAnswer::Cancel => PasteAnswer::RunLineByLine,
    };
    match key {
        Key::Named(NamedKey::Tab) if modifiers.is_empty() || modifiers == ModifiersState::SHIFT => {
            Some(PasteCardKey::Focus(other))
        }
        _ if !modifiers.is_empty() => None,
        Key::Named(NamedKey::Enter) => Some(PasteCardKey::Answer(focus)),
        Key::Named(NamedKey::Escape) => Some(PasteCardKey::Answer(PasteAnswer::Cancel)),
        _ => None,
    }
}

/// The rung, resolved to where its caret comes from. **Total**, and the one place
/// that decides.
#[must_use]
pub(crate) fn ime_caret_source(owner: ImeOwner) -> ImeCaretSource {
    match owner {
        ImeOwner::Rename
        | ImeOwner::GraphSearch
        | ImeOwner::GitPrompt
        | ImeOwner::Preview
        | ImeOwner::Search
        | ImeOwner::QuestionField
        | ImeOwner::Palette
        | ImeOwner::SettingsField => ImeCaretSource::Field,
        ImeOwner::Modal | ImeOwner::FilesTree => ImeCaretSource::Nowhere,
        ImeOwner::Shell => ImeCaretSource::TerminalCursor,
    }
}

/// **A composition belongs to the field it began in, and a cancel is a request**
/// (§7.1.5a″; review 2026-09-17 P2).
///
/// [`Runtime::cancel_composition`] asks an input method to stop; `ImmNotifyIME`
/// answers a bool and §7.1.5a″ already names a method that says no. And whether
/// it says yes or no, **the answer arrives after the keyboard has already
/// moved**: winit buffers its callbacks until the application returns
/// (`platform_impl/windows/event_loop/runner.rs`, `macos/app_state.rs`), so the
/// events an ending composition produces are delivered against the field the
/// gesture moved to. Every rung of `ime_input` resolves the owner *now*, so
/// those letters would be inserted into whatever the keyboard has arrived in.
/// The ruling is that this must never happen, and a request cannot be what
/// enforces it.
///
/// **The rule, in full.** A composition's **origin** is the identity of the
/// keyboard owner it began under ([`CompositionOrigin`]), set by the first
/// non-empty pre-edit. A **commit** is delivered only when there is no
/// composition behind it — which is how an input method sends a single
/// character — or when its origin is the field that would receive it now;
/// otherwise it is discarded, everywhere. The origin is **not** cleared by
/// `cancel_composition`, by `Ime::Enabled` or `Ime::Disabled`, or by the window
/// losing and regaining focus: those are lifecycle notices about the method, and
/// a barrier a notice can take down is not a barrier.
///
/// **What ends a composition, given that a cancel cannot be trusted to.** An
/// empty pre-edit is the letters coming off the glass, and it is the last thing
/// every ending does. Where it arrives says what it is:
///
/// * **in the field the composition began in** — the reader pressed `Esc` where
///   they were typing — it is simply over;
/// * **anywhere else** — the ending crossed a field boundary, which is exactly
///   the case this whole rule is about — it puts the composition into
///   [`Composing::Retiring`], and the **very next composition event** decides.
///   A commit is that composition finishing with a result and is judged by the
///   origin (so a refused cancel's letters are discarded); anything else means
///   it finished without one, and the composition retires with no verdict owed.
///
/// **That next-event boundary is exact rather than approximate**, and pinned
/// winit is what makes it so: every `Ime::Commit` it emits is sent immediately
/// after an `Ime::Preedit("")` — adjacent send calls, not adjacent source lines
/// — at all three sites, with no event in between (see [`Composing::Retiring`]
/// for the file and line of each). So a finishing commit cannot arrive anywhere
/// but immediately after its own clear, and an honoured cancel — whose empty
/// pre-edit comes alone — is not mistaken for one. No clock and no turn boundary
/// is involved. **The adjacency proves there is no event between a clear and its
/// result; it does not prove that the clear this window is looking at was the
/// first one** (bound ③).
///
/// **Three bounds, stated rather than hidden.**
///
/// ① A method that answers a refused cancel with a *non-empty* pre-edit is
/// indistinguishable from a reader beginning to type, so it re-homes. Those
/// letters are drawn at the new caret before any commit — a picture that can be
/// seen and refused, not bytes on a command line — and the alternative is
/// refusing the first real composition after every focus change.
///
/// ② A composition abandoned with **no event at all** — no commit and no empty
/// pre-edit — leaves its origin standing, so the next committed character in
/// another field arrives as `Retiring` + commit and is discarded. That is one
/// character, after which the window is idle and everything works; and it is
/// indistinguishable by event order from a refused cancel's late result, which
/// is the thing §7.1.5a″ forbids. The conservative side is the ruling's own:
/// never insert into a field the text did not begin in. Neither pinned backend
/// produces it — an ending always emits its result or its empty pre-edit — so
/// the order that would pay for it is one that has to be invented.
///
/// ③ **A double clear followed by the old result is delivered**, and this is the
/// bound the next-event boundary buys the other two with. `In(A)` → the
/// cancel-time empty pre-edit arrives at B → `Retiring(A)` → a *second* empty
/// pre-edit arrives at B → `Idle`, because an empty pre-edit with no commit
/// behind it is exactly what an honoured cancel looks like → `Commit(old text)`
/// is then judged against `Idle` and **reaches B**. It is not a hole that could
/// be closed by looking harder: those two states are the same states an honoured
/// cancel followed by the reader's own punctuation passes through, which is the
/// case ② above pays for, and the two orders are identical event for event.
/// Refusing here would put the honoured cancel's cost back.
///
/// Windows can *represent* it — a zero `lparam` clears the composition string
/// without disabling composition (`event_loop.rs:1537-1542`), so a later
/// `GCS_RESULTSTR` on the same context can still send the pair — and macOS
/// cannot, because `unmarkText` removes the marked text that `insertText:`
/// requires before it will commit at all (`view.rs:340`, `:411`). No supported
/// input method is shown to clear its composition string and then commit the old
/// text, so this is a shape the platform admits rather than a sequence anything
/// is known to produce.
pub(crate) fn composition_ruling(
    state: &Composing,
    here: &CompositionOrigin,
    event: ComposingEvent,
) -> CompositionRuling {
    match event {
        ComposingEvent::Opens => CompositionRuling {
            deliver: true,
            next: ComposingAfter::AdoptHere,
        },
        ComposingEvent::Clears => CompositionRuling {
            deliver: true,
            next: match state {
                // An ending that has not crossed a boundary, and an empty
                // pre-edit with nothing behind it: over, with nothing owed.
                Composing::Idle => ComposingAfter::Unchanged,
                Composing::In(origin) if origin == here => ComposingAfter::Idle,
                // The ending reached us in another field. One event decides.
                Composing::In(_) => ComposingAfter::Retire,
                // A second empty pre-edit with no commit between: the first
                // ending had no result, so there is nothing left to judge.
                Composing::Retiring(_) => ComposingAfter::Idle,
            },
        },
        ComposingEvent::Commits => CompositionRuling {
            deliver: state.origin().is_none_or(|origin| origin == here),
            next: ComposingAfter::Idle,
        },
    }
}

/// Which of the three a winit composition event is, or `None` for the two that
/// are the window's own bookkeeping.
///
/// Written beside [`composition_ruling`] rather than inside it so that the
/// ruling can be read — and tested — without constructing winit's event.
pub(crate) const fn composing_event_of(event: &Ime) -> Option<ComposingEvent> {
    match event {
        Ime::Preedit(text, _) if !text.is_empty() => Some(ComposingEvent::Opens),
        Ime::Preedit(..) => Some(ComposingEvent::Clears),
        Ime::Commit(_) => Some(ComposingEvent::Commits),
        Ime::Enabled | Ime::Disabled => None,
    }
}

/// Whether a shell has the keyboard — `InputOwner == Terminal`.
///
/// **A blink means "typing lands here", and nothing else** (user report + ruling,
/// 2026-08-13). The split block had already ruled that an unfocused pane's caret
/// freezes and fades, but it was written when the only way to lose the keyboard
/// was to focus *another terminal*: it answered "which pane" and never "which
/// kind of thing". Every owner above is a way for the keyboard to leave every
/// shell at once, and against all of them the window's one lit caret was claiming
/// a keystroke it would not receive.
pub(crate) fn keyboard_owner_is_a_shell(owner: KeyboardOwner) -> bool {
    matches!(ime_owner(owner), ImeOwner::Shell)
}

fn settings_key_of(key: &Key, modifiers: ModifiersState, repeat: bool) -> settings::SettingsKey {
    if modifiers.control_key() || modifiers.alt_key() || modifiers.super_key() {
        return settings::SettingsKey::Other;
    }
    match key {
        Key::Named(NamedKey::Tab) => settings::SettingsKey::Tab {
            backwards: modifiers.shift_key(),
        },
        Key::Named(NamedKey::ArrowDown) => settings::SettingsKey::Down,
        Key::Named(NamedKey::ArrowUp) => settings::SettingsKey::Up,
        // The two that cross between the rail and the page (2026-08-17).
        Key::Named(NamedKey::ArrowLeft) => settings::SettingsKey::Left,
        Key::Named(NamedKey::ArrowRight) => settings::SettingsKey::Right,
        Key::Named(NamedKey::Home) => settings::SettingsKey::Home,
        Key::Named(NamedKey::End) => settings::SettingsKey::End,
        Key::Named(NamedKey::Enter | NamedKey::Space) if !repeat => settings::SettingsKey::Activate,
        Key::Named(NamedKey::Escape) if !repeat => settings::SettingsKey::Escape,
        _ => settings::SettingsKey::Other,
    }
}

/// Whether this press is the one that has to read the clipboard first.
///
/// Split out so that the reading happens *before* the editor is borrowed, which
/// is the borrow order `settings_field_key` already keeps for the same reason.
///
/// **The window's own paste predicate** (B-AUDIT-046 RT-1): `Shift+Insert` and
/// `Ctrl+Shift+V` are a paste in this box exactly as they are at the terminal's
/// rung, rather than a `Ctrl+V` of its own spelling.
pub(crate) fn rename_pastes(key: &Key, modifiers: ModifiersState) -> bool {
    input::is_paste_shortcut(key, modifiers)
}

pub(crate) fn rename_key(
    editor: &mut TabRename,
    key: &Key,
    modifiers: ModifiersState,
    clipboard: &mut RenameClipboard,
) -> RenameVerdict {
    use text_field::TextMove;
    // A chord is not text: an Alt- or Win-modified key is swallowed unhandled,
    // and letting it through to the terminal is exactly what §7.1.5 forbids.
    //
    // **`Ctrl` is no longer part of that sentence** (0.3). It was, for as long as
    // this editor had no clipboard and no word verbs — "the editor has no verb
    // for it" was true, and swallowing was the honest answer. The migration onto
    // `TextField` gave it both, so the chords below are verbs this field really
    // has; what is left in the swallow arm is every `Ctrl` chord it still has no
    // answer for, which goes nowhere for the reason it always did.
    //
    // **Both halves are asked of the platform since M1-7**, and on this one they
    // answer exactly what they answered before: the modifier a chord of this
    // application wears is Control here and Command on a Mac, and the one that
    // is left over is the child's. So the swallow arm keeps `Win`-modified keys
    // out of this field here and `Ctrl`-modified ones out of it there, and the
    // verbs below open on the one modifier that means *this window* on the
    // machine they are being pressed on.
    let chorded = modifiers.alt_key() || input::is_terminal_chord(modifiers);
    // AltGr arrives as Ctrl+Alt and is *typing*, so it is not a chord at all —
    // `preview_edit::command` makes the same exemption on the one other surface
    // that takes characters. (It still falls into the swallow arm above, as it
    // always has; this only keeps the doors below from opening on it.)
    let control = input::is_command_chord_alone(modifiers);
    let shift = modifiers.shift_key();
    // A copy and a cut put the same run on the clipboard and differ in what they
    // leave behind, so the run is taken once — and a press with nothing selected
    // puts nothing there rather than emptying it.
    let take_selection = |editor: &TabRename| {
        let selected = editor.field.selected_text();
        (!selected.is_empty()).then(|| selected.to_owned())
    };
    match key {
        Key::Named(NamedKey::Enter) => return RenameVerdict::Commit,
        Key::Named(NamedKey::Escape) => return RenameVerdict::Cancel,
        _ if chorded => {}
        // **`Ctrl+A` — select the whole draft** (user ruling 2026-08-20), and it
        // is **not a row of `shortcuts::BINDINGS`**: that table is the registry
        // of chords this window *claims from a shell*, and while this editor
        // holds the keyboard there is no shell to claim anything from. The way
        // back to the suffix a file's box deliberately leaves out of its opening
        // selection.
        Key::Character(text) if control && text.eq_ignore_ascii_case("a") => {
            editor.field.select_all();
        }
        Key::Character(text) if control && text.eq_ignore_ascii_case("c") => {
            clipboard.copied = take_selection(editor);
        }
        Key::Character(text) if control && text.eq_ignore_ascii_case("x") => {
            clipboard.copied = take_selection(editor);
            if clipboard.copied.is_some() {
                editor.field.delete();
                editor.clamp_scroll();
            }
        }
        // Every other `Ctrl`-letter chord: swallowed, for the reason the whole
        // ladder is ordered by — the thing underneath this editor is a shell.
        _ if control && !matches!(key, Key::Named(_)) => {}
        // `Ctrl+Backspace` takes the word behind the caret, and the word is the
        // one `Ctrl+←` stops at — which is what stops the two disagreeing about
        // where a word starts.
        Key::Named(NamedKey::Backspace) if control => {
            editor.field.delete_word_back();
            editor.clamp_scroll();
        }
        Key::Named(NamedKey::Backspace) => {
            editor.field.backspace();
            editor.clamp_scroll();
        }
        Key::Named(NamedKey::Delete) => {
            editor.field.delete();
            editor.clamp_scroll();
        }
        Key::Named(NamedKey::ArrowLeft) => {
            editor.field.step(
                if control {
                    TextMove::WordLeft
                } else {
                    TextMove::Left
                },
                shift,
            );
            editor.clamp_scroll();
        }
        Key::Named(NamedKey::ArrowRight) => editor.field.step(
            if control {
                TextMove::WordRight
            } else {
                TextMove::Right
            },
            shift,
        ),
        Key::Named(NamedKey::Home) => {
            editor.field.step(TextMove::Home, shift);
            editor.first_visible = 0;
        }
        Key::Named(NamedKey::End) => editor.field.step(TextMove::End, shift),
        // `Space` is the one printable character winit reports as a named key,
        // so it needs the same door the characters use rather than a verb.
        Key::Named(NamedKey::Space) => editor.insert(" "),
        Key::Character(text) => editor.insert(text),
        _ => {}
    }
    RenameVerdict::Held
}

/// Where Ctrl+Shift+1..9 lands, if it lands anywhere.
///
/// The chord names an ordinal the user can count on the strip, so it is 1-based
/// here and 0-based nowhere else; an ordinal past the end of the strip is
/// ignored rather than clamped onto the last tab.
pub(crate) fn goto_tab_index(tab_count: usize, ordinal: u8) -> Option<usize> {
    let index = usize::from(ordinal).checked_sub(1)?;
    (index < tab_count).then_some(index)
}

/// Where the IME's caret is drawn inside a composition — or `None` for "at
/// the end".
///
/// winit hands over `Some((start, end))`, and the pair means **two different
/// things** depending on whether it is collapsed. Collapsed (`start == end`) it
/// is `GCS_CURSORPOS`, the caret proper. Open (`start < end`) it is not a caret
/// at all: winit derives it from `GCS_COMPATTR`, and it is the *target clause*
/// — the run of characters the IME has marked `ATTR_TARGET_CONVERTED` /
/// `ATTR_TARGET_NOTCONVERTED`, which Microsoft Pinyin does now and then during
/// ordinary typing (the syllable it is currently converting), and which spike
/// 04 happened never to catch. Reading `start` as the caret in that case put
/// the bar in the middle of `ran` (user report, 2026-08-16: "ra|n", not every
/// time, same pinyin). A clause is a highlight, not a position; while the IME
/// is showing one, the caret belongs where every terminal draws it — at the end
/// of the composition — which is what `None` means downstream
/// (`bt_render::compose_preedit` takes `text.len()`).
///
/// Styling the clause itself is still the day-someone-asks item spike 04 left
/// it as; this only stops mistaking it for a caret.
pub(crate) fn preedit_caret_byte(cursor_range: Option<(usize, usize)>) -> Option<usize> {
    match cursor_range {
        Some((start, end)) if start == end => Some(start),
        _ => None,
    }
}

pub(crate) fn ime_commit_bytes(text: &str) -> Vec<u8> {
    text.as_bytes().to_vec()
}

/// A caret rectangle the frame produced, moved from the terminal seat's
/// coordinates into the window's — what winit and IMM32 are asking for.
///
/// The identity for a lone leaf is the point: its seat origin is `(0, 0)`, so
/// this is the number that was passed before seats existed.
/// A caret's line box, as winit and IMM32 want it: a whole-pixel origin and a
/// size, both in window pixels.
///
/// The **size is the line**, not the bar: `set_ime_cursor_area` places the
/// candidate window clear of `position + size`, so handing it the caret's own
/// hairline height would hang the list halfway up the field it is meant to stand
/// under. One pixel is the floor on both axes because a zero-sized exclusion
/// rectangle is not one.
#[must_use]
pub(crate) fn ime_cursor_area_of(line: [f32; 4]) -> ImeCursorArea {
    let x = line[0].round();
    let y = line[1].round();
    ImeCursorArea {
        x: x as i32,
        y: y as i32,
        width: (line[2].round() - x).max(1.0) as u32,
        height: (line[3].round() - y).max(1.0) as u32,
    }
}

/// **Whether a composition has outlived the field it was typed into** (user
/// report 2026-09-12; `docs/DESIGN.md` §7.1.5a″).
///
/// The ruling in one line: **a composition belongs to the field it started in,
/// and when that field goes away the composition is cancelled — never committed
/// into whatever is holding the keyboard next.** The reporter typed `gif` into
/// the command palette with an input method on, picked the file, and the
/// palette closed with the candidate list still floating over the picture it had
/// opened, attached to nothing; clicking the page did not put it away, because
/// nothing in this window had ever ended a composition and Windows only ends one
/// on a blur.
///
/// A function of the two origins and of nothing else, so that every site the
/// keyboard can move at is answered by the same sentence rather than by its own
/// idea of when a field has gone: what makes a composition stale is not which
/// gesture moved the keyboard, it is that the keyboard is somewhere else.
///
/// **Origins, not rungs** (plan row 118): `composing` is the field a live
/// composition began in and `here` the field the keyboard is in now, each named
/// down to the instance, so two shells, two pages or two name boxes are two
/// fields here although they are one rung of [`ime_owner`]'s ladder.
#[must_use]
pub(crate) fn composition_outlived_its_field(
    composing: Option<&CompositionOrigin>,
    here: &CompositionOrigin,
) -> bool {
    composing.is_some_and(|started_in| started_in != here)
}

/// **The window's input-method facts, as the platform reads them now** — through
/// the window seam's facts door ([`WindowHost::ime_facts`]), so a headless window
/// answers what its test scripted and a native one reads the system.
///
/// **One named reading for every caller** — the bracket line (`ime_bracket_line`),
/// the `IME observation` line (`write_ime_observation`) and the plain-text probe
/// (`observe_ime_key`) — kept as a function of its own because it is the mutation
/// point `runtime::keyboard::tests::a_restart_inside_a_live_composition_writes_the_windows_native_facts`
/// names: a reading that goes round the door here answers default facts on a
/// headless window, and that test goes red.
fn ime_native_facts(window: &impl WindowHost) -> ime_report::NativeFacts {
    window.ime_facts()
}

/// **Whether this platform keeps a system caret at all** (T-CARET-EVERY-LAYOUT,
/// review F5, ruled 2026-10-27). Windows' `ImeSystemCaret` is the hidden Win32
/// caret Pinyin, Magnifier, the emoji panel and every `GetGUIThreadInfo` reader
/// follow; the Mac's is a no-op, so feeding its slot would compute an area on
/// every offer and book a held area's wake for nothing. A value read off the
/// platform crate (§4.3), not a `cfg` of this one.
const SYSTEM_CARET_FED: bool = matches!(
    bt_platform::host_platform(),
    bt_platform::HostPlatform::Windows
);

#[cfg(test)]
#[path = "keyboard_tests.rs"]
mod tests;
