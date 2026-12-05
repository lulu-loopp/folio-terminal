//! `profiles` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use crate::runtime::tabs::tab_surface;
use crate::window_seam::prelude::*;
use crate::{
    FilesFocusArrival, MachineNews, Popup, ProgramNews, Runtime, ShellSession, ShownProgramRows,
    TabSurface, cli, i18n, launch_wire, pane_folder, persist, profiles, programs_lane, seats,
    settings, shell_integration, text_field, toast,
};
use anyhow::Result;
use bt_layout::SeatId;
use bt_render::{FrameSource, FrameTrigger};
use std::path::PathBuf;
use std::time::Instant;

impl<B: Backend> Runtime<'_, B> {
    /// **Which profile a second launch's tab starts as, and what could not be
    /// honoured** (§7.59).
    ///
    /// Through [`cli::resolve`] and not through a rule of this door's own, which
    /// is the whole reason the request carries the id the caller *typed* rather
    /// than an index: `folio --profile fish` means the same thing whether or not
    /// a Folio was already running, including what it means when this build has
    /// no such profile — the default, and a card that says so.
    ///
    /// The folder is handed to [`Self::new_tab_with_profile`] in Windows' own
    /// namespace rather than the crossed one this returns beside the profile,
    /// because that door crosses it itself; what is taken from here is the
    /// profile and the list of things to say out loud.
    pub(crate) fn launch_profile(
        &self,
        request: &launch_wire::LaunchRequest,
    ) -> (String, Vec<cli::CliRefusal>) {
        let plan: cli::CliPlan = cli::resolve(
            &cli::CliRequest {
                cwd: request.cwd.clone(),
                profile: request.profile.clone(),
                path: None,
                embedding: false,
                new_window: request.new_window,
                tab: request.tab,
                with_environment: request.carried_environment.is_some(),
                origin: request.origin,
                update_trial: None,
                update_failed: None,
                update_feed: None,
                update_journal_held: None,
                update_held_file: None,
            },
            self.default_profile(),
            cli::machine_path_kind,
        );
        (
            plan.profile
                .map_or_else(|| profiles::DEFAULT_IDENTITY.to_owned(), profiles::id),
            plan.refusals,
        )
    }

    /// The picker's verb: a tab on the profile the row names, optionally
    /// standing somewhere the caller has already been told.
    ///
    /// The profile parameter is the whole of the difference between the `+` and
    /// a picker row, and it is here rather than deeper because this build
    /// launches one shell: routing it further would be a parameter carried
    /// through three call frames to be ignored at the end of them. What the door
    /// has to be is *open* — one entry point that takes which profile, so a
    /// second profile is a launcher and not a new path through the tab
    /// machinery.
    ///
    /// **`place` overrides the inheritance and does not merely feed it** (user
    /// ruling 2026-08-20, `New terminal in folder…`). `cwd_for_spawn` answers
    /// "where does a tab opened from *this* pane start", which is the right
    /// question for every other door and the wrong one for this one: the folder
    /// was named out loud in a dialog, and translating it out of the pane you
    /// happened to be looking at would let the pane overrule the answer. `None`
    /// is therefore "nobody said", and only then is the pane asked.
    ///
    /// It arrives in **the chooser's** namespace, which is Windows', and is
    /// crossed into the profile's here — the same crossing `cwd_for_spawn` makes
    /// on the other branch, because [`LeafSeed::cwd`] is by contract already
    /// written in the namespace of the profile that will be spawned. A profile
    /// that has no name for the chosen folder inherits nothing rather than a
    /// path it cannot read, which is `cwd_for_spawn`'s own rule and not a second
    /// one: it then starts where a fresh tab of that profile starts.
    pub(crate) fn new_tab_with_profile(
        &mut self,
        profile: &str,
        place: Option<PathBuf>,
    ) -> Result<()> {
        self.new_tab_with_profile_carrying(profile, place, None)
    }

    /// [`Self::new_tab_with_profile`], with the environment a launch carried into the tab
    /// (`--with-environment`, owner ruling 2026-10-05) — the door a handed-over launch takes.
    pub(crate) fn new_tab_with_profile_carrying(
        &mut self,
        profile: &str,
        place: Option<PathBuf>,
        environment: Option<crate::cli::CarriedEnvironment>,
    ) -> Result<()> {
        // **Both facts are read off the *same* leaf** — the focused session,
        // which is also what `working_directory()` is asked of. A profile taken
        // from one pane and a directory from another would be the exact mismatch
        // the rule exists to prevent. A tab with no shell reports no folder
        // (§7.1.6h), which `cwd_for_spawn` already has an answer for: a new tab
        // opened from a folder tab starts where a fresh one would.
        //
        // This wrapper is the whole of what "the pane you are looking at" means,
        // and it is the only thing that separates every existing door from the
        // one 丙2 added — see [`Self::new_tab_seeded_from`].
        let source_cwd = self
            .focused()
            .and_then(ShellSession::place_for_a_new_tab_beside);
        let source_profile = self.session_profile();
        self.new_tab_seeded_from(profile, place, &source_profile, source_cwd, environment)
    }

    /// Where the profile picker hangs right now, or `None` when it is shut.
    ///
    /// `&mut self` because the menu is content-sized and measuring a string goes
    /// through the renderer's font system, which shapes and caches as it goes.
    pub(in crate::runtime) fn profile_menu_layout(
        &mut self,
    ) -> Option<profiles::ProfileMenuLayout> {
        if !self.window.profile_menu.is_open() {
            return None;
        }
        let now = Instant::now();
        let scale = self.window.renderer.scale_factor() as f32;
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        // The button that opened the menu is the button the menu hangs off, and
        // which surface holds it is [`profile_menu_anchor`]'s whole subject —
        // three geometries and a precedence rule, kept pure and kept out of
        // here, because the version that lived inline picked its answers in an
        // order that could return out of the function between them. See that
        // function's doc for the dead switch this shape exists to prevent.
        //
        // All three surfaces are measured before the choice is made rather than
        // measured inside the arm that wants them. That is what "pure" costs and
        // what it buys: every one of the three is a pure function of numbers this
        // window already has, and none of them can now abort the walk.
        let column = self
            .window
            .focus_mode
            .then(|| self.focus_rail_geometry_now(now))
            .flatten();
        let rail = self.rail_geometry_now(now);
        let strip = seats::tab_strip_geometry(
            width as f32,
            scale,
            self.platform_chrome(),
            &self.tab_trailers(now),
            self.window.active_tab,
            self.window.tab_scroll,
        );
        // The posture the three geometries above were measured against, not the
        // stored preference: `rail_geometry_now` and `focus_rail_geometry_now`
        // both read `sampled_rail(now)`, so anything else here would be asking
        // the walk to choose between boxes solved for a different window.
        let (anchor, side) = profile_menu_anchor(
            column.as_ref(),
            rail.as_ref(),
            strip.new_tab_menu,
            self.sampled_rail(now),
        )?;
        // The menu is content-sized, so laying it out is a measuring job — the
        // same renderer, the same font, the same call `build` makes when it
        // draws the strings this width was computed from.
        // The effective table, for the one row of this menu that is also a row
        // of it — see `ProfileMenuLayout::files_pane_accel`.
        let shortcuts = &self.app.shortcuts;
        let recent = self.app.recent.entries();
        // The machine, taken beside the two above and for their reason: it is
        // read here as well as at the draw because since 2026-08-29 it decides
        // which rows the list has (`ProfileTable::offered_to_start`).
        let programs = &self.app.profile_programs;
        let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
        let mut measure = |text: &str, size: f32| renderer.measure_chrome_text(gpu, text, size);
        Some(profiles::layout(
            anchor,
            side,
            programs,
            (width as f32, height as f32),
            scale,
            recent,
            shortcuts,
            &mut measure,
        ))
    }

    /// Which profile the `+` starts, the window is titled after and the picker
    /// marks `default` — the user's setting, resolved against this machine.
    ///
    /// One reader, called by all four, and that is the point of it being a method
    /// rather than a field: the setting can change mid-session and a field would
    /// have to be refreshed by whoever wrote it, in every place they wrote it.
    /// [`profiles::default_profile`] is cheap — a walk of four entries and an
    /// array index — and none of these callers is a hot path.
    ///
    /// `None` while the rows it reads are unanswered (T-PROGRAMS-REFRESH): a surface names no
    /// default until the machine has decided it.
    pub(crate) fn default_profile(&self) -> Option<usize> {
        profiles::default_profile(
            &self.app.settings_store.loaded().default_profile,
            &self.app.profile_programs,
        )
    }

    /// The same answer in the spelling a seed takes it in (T-PROFILE-TABLE-MOVE).
    ///
    /// The resolution itself is a question about *this* table and is asked here,
    /// against the table as it stands; what leaves this function is the row's
    /// stable id, because everything downstream of a new-tab door holds its
    /// profile across at least one gesture — a folder chooser, a tear-out, a
    /// save — and a position does not survive one.
    ///
    /// [`profiles::DEFAULT_IDENTITY`] while undecided: the pane it seeds is born when the answer
    /// lands, as the default the machine then has.
    pub(in crate::runtime) fn default_profile_id(&self) -> String {
        profiles::default_profile_identity(
            &self.app.settings_store.loaded().default_profile,
            &self.app.profile_programs,
        )
    }

    /// Whether that answer came from the machine rather than from the reader —
    /// the Profiles page's badge, and nothing else asks.
    ///
    /// A second call rather than one function answering both, for the reason
    /// above: this is derived where it is drawn, and the two readings cannot
    /// drift because [`profiles::default_profile_is_automatic`] and
    /// [`profiles::default_profile`] ask the same private rule.
    pub(crate) fn default_profile_is_automatic(&self) -> bool {
        profiles::default_profile_is_automatic(
            &self.app.settings_store.loaded().default_profile,
            &self.app.profile_programs,
        )
    }

    /// The `˅`'s verb: show the profile list, or put away the one on screen.
    ///
    /// **E61's rule stated in both directions.** The root menu's opener has
    /// always closed this one; this one did not close the root menu, and got
    /// away with it only because the press that opens it also falls through the
    /// root menu's outside-press handler on its way here. That is precisely the
    /// "mutual exclusion left to a press falling through" the mock-up's own
    /// judgement forbids — it holds until some other door (a chord, a menu row,
    /// a restored gesture) opens this menu without a press in the right place.
    pub(in crate::runtime) fn toggle_profile_menu(&mut self) -> Result<()> {
        self.close_popups_except(Popup::Profile);
        // Whichever way the toggle goes, the picker that was up (if any) is
        // gone and takes its pin with it (owner ruling 2026-09-23); a press that
        // opened a fresh one pins it on its own way out.
        self.window.chevrons.menu_gone(Popup::Profile);
        self.window.profile_menu.toggle();
        // A menu that lists programs opening asks the machine again; it draws now from the
        // answer it holds, and re-lays out when a newer one lands (T-PROGRAMS-REFRESH).
        if self.window.profile_menu.is_open() {
            self.ask_the_program_walk(programs_lane::Trigger::ProgramMenu);
        }
        self.start_chevron_turn();
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Put the picker away and repaint if it was up. Every press that is not the
    /// chevron's and not the menu's own goes through here first, exactly as the
    /// mock-up's document-level `click` handler does.
    pub(in crate::runtime) fn close_profile_menu(&mut self) -> Result<bool> {
        if !self.window.profile_menu.is_open() {
            return Ok(false);
        }
        // **Through [`Self::close_popup`] rather than past it** (§7.1.6e″). This
        // used to shut the picker itself and turn the arrow itself, which is a
        // second spelling of the one arm E61 exists to keep single — and the day
        // that arm grew a third thing to do (re-asking the rail's zone, because
        // the panel this list was holding out may now have to park) was the day
        // the copy started being wrong. The arrow still turns: that is
        // `close_popup`'s own `Profile` arm, unchanged.
        self.close_popup(Popup::Profile);
        // The gate goes with it. A grace still running against a menu that has
        // already gone would fire a second close on an empty state — harmless
        // today, and exactly the kind of live clock that stops being harmless
        // when a third chevron is added.
        self.window.chevrons.profile.clear();
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// One press on a row's arrows: move it up, or move it down.
    ///
    /// **Both leave through [`Self::store_profiles`]**, which is the one place
    /// the file, the programs probe and the window's measurements are moved
    /// together. A verb that wrote the table and forgot one of the three would be
    /// a list that changed on screen and not on disk, or a duplicate whose
    /// program had never been looked for and which therefore drew itself greyed.
    pub(crate) fn apply_profile_action(&mut self, action: settings::ProfileAction) -> Result<()> {
        let moved = match action {
            settings::ProfileAction::MoveUp(index) => profiles::move_profile(index, false),
            settings::ProfileAction::MoveDown(index) => profiles::move_profile(index, true),
        };
        if !moved {
            return Ok(());
        }
        self.store_profiles()
    }

    /// Open the editor sub-page on one profile, seeded from the table.
    ///
    /// **Seeded and not bound**: the fields hold text and the table holds the
    /// answer, and every keystroke that the table will take is pushed straight
    /// through to it (§7.1.6c-4a — this dialog writes on change, there is
    /// nothing to save). What the fields exist for is the moment in between,
    /// where a name is half typed and a path is being pasted.
    pub(crate) fn open_profile_editor(&mut self, index: usize) -> Result<()> {
        if index >= profiles::count() {
            return Ok(());
        }
        let program = profiles::program_text(index, self.app.profile_programs.row_program(index));
        self.window.settings.open_editor(settings::ProfileEditor {
            index,
            name: text_field::TextField::holding(&profiles::display_title(index)),
            program: text_field::TextField::holding(&program),
            args: text_field::TextField::holding(&profiles::join_arguments(&profiles::args(index))),
            env: profiles::env(index)
                .into_iter()
                // The three the terminal fills in are not here: they are what it
                // says to every session, and a copy of them in editable state is
                // the invisible second layer plan §1.7 exists to abolish.
                .map(|(name, value)| {
                    (
                        text_field::TextField::holding(&name),
                        text_field::TextField::holding(&value),
                    )
                })
                .collect(),
            refusal: None,
            program_refusal: None,
        });
        self.window.settings_scroll = 0.0;
        Ok(())
    }

    /// Take one profile out of the table, and put a card up that can put it back.
    ///
    /// **Immediate, with an undo, and no confirmation** (plan §2.3): this dialog
    /// has no dirty gate to route a question through and every choice in it is
    /// written the instant it is made, so what an irreversible one is owed is a
    /// way back rather than a second question.
    ///
    /// The card names one fact and it is a fact this window holds: how many panes
    /// in it are running the profile, and that they keep running. It does not
    /// count seeds on disk — a number read out of a session file at delete time
    /// can be wrong by the day it matters, and the honest place for that is the
    /// degrade banner the restarting seat already prints.
    pub(crate) fn delete_profile(&mut self, index: usize) -> Result<()> {
        let title = profiles::title(index).to_owned();
        // **The row's id, read before the table moves**, because that is what the
        // panes are holding: counting them by position would count whichever rows
        // happen to sit where this one sat, and after the delete there is no
        // position left to ask about at all.
        let subject = profiles::id(index);
        let panes = self
            .sessions
            .values()
            .filter(|crate::TerminalPane { session: leaf, .. }| {
                leaf.launch_facts().profile == subject
            })
            .count();
        let Some(removed) = profiles::delete(index) else {
            return Ok(());
        };
        // The editor was standing on the row that has gone, so the page it was
        // showing is not there any more. Back to the list, which is where a
        // reader who has just deleted something is looking.
        if self
            .window
            .settings
            .editor()
            .is_some_and(|editor| editor.index == index)
        {
            self.window.settings.close_editor();
        }
        self.store_profiles()?;
        let id = self.toast_with_verb(
            toast::ToastKind::Info,
            toast::ToastAnchor::Window,
            i18n::profile_deleted(&title, panes),
            i18n::Text::ProfilesUndo.text(),
        )?;
        self.window.profile_undo = Some((id, removed, index));
        Ok(())
    }

    /// The card's verb: put the row back where it was, with its own id.
    ///
    /// A verb pressed on a card that is no longer the one holding the undo does
    /// nothing — see [`WindowRuntime::profile_undo`].
    pub(in crate::runtime) fn take_profile_undo(&mut self, card: toast::ToastId) -> Result<()> {
        let Some((id, profile, at)) = self.window.profile_undo.take() else {
            return Ok(());
        };
        if id != card {
            self.window.profile_undo = Some((id, profile, at));
            return Ok(());
        }
        profiles::reinsert(profile, at);
        self.store_profiles()
    }

    /// **`Enable via $PROFILE` on row `index`**, from its button or its `⋯`: the
    /// install worker is asked for that row's program and arguments, on behalf of
    /// this window — against the profile as the check the row is drawn from read
    /// it (0.4.8 G7), which the writer compares with the file before it edits.
    pub(crate) fn enable_via_profile(&mut self, index: usize) {
        let id = profiles::id(index);
        if let Some(program) = self.app.profile_programs.program(&id).map(PathBuf::from)
            && shell_integration::is_powershell(&program)
        {
            let seen = shell_integration::powershell_profile_seen(&program);
            shell_integration::begin_profile_install(
                program,
                profiles::launch_arguments_of(index),
                seen,
                self.window_id(),
            );
        }
    }

    /// Remove the one managed line added by the toast this window is holding.
    pub(in crate::runtime) fn take_powershell_profile_undo(&mut self, card: toast::ToastId) {
        let Some((id, program, edit)) = self.window.powershell_profile_undo.take() else {
            return;
        };
        if id != card {
            self.window.powershell_profile_undo = Some((id, program, edit));
            return;
        }
        shell_integration::begin_profile_install_undo(program, edit, self.window_id());
    }

    /// **One answer to this window's Enable or Undo**, as the window shows it: a written line is
    /// an `Info` card carrying the Undo; a refusal — the writer's own, or a worker that did not run
    /// to its end (T-PROFILE-INSTALL-REFUSED-START) — an `Error` card with the reason; a line
    /// already there, or an Undo that landed, nothing (the row redraws from the observation).
    pub(crate) fn deliver_profile_install(
        &mut self,
        outcome: shell_integration::ProfileInstallOutcome,
    ) -> Result<()> {
        match outcome {
            shell_integration::ProfileInstallOutcome::Installed { program, edit } => {
                let id = self.toast_with_verb(
                    toast::ToastKind::Info,
                    toast::ToastAnchor::Window,
                    i18n::Text::ShellProfileAddedToast.text(),
                    i18n::Text::ProfilesUndo.text(),
                )?;
                self.window.powershell_profile_undo = Some((id, program, edit));
            }
            shell_integration::ProfileInstallOutcome::Refused(reason)
            | shell_integration::ProfileInstallOutcome::UndoRefused(reason) => {
                self.toast(
                    toast::ToastKind::Error,
                    toast::ToastAnchor::Window,
                    Some(i18n::Text::ShellProfileRefused.text().to_owned()),
                    reason,
                )?;
            }
            shell_integration::ProfileInstallOutcome::Present
            | shell_integration::ProfileInstallOutcome::Undone => {}
        }
        Ok(())
    }

    /// Write the table to `profiles.json` and re-probe what it can start.
    ///
    /// **Three things move together and are moved in one place**: the file, the
    /// programs probe (a duplicate is a new row whose executable has never been
    /// looked for) and the window's own measurements, which follow
    /// `profiles::profile_revision` through `LayoutKey`. Every verb in this
    /// window that changes the table calls this and nothing else does.
    ///
    /// The sentence used to read *anything* that changes the table, and
    /// §7.1.6c-6d retired that word rather than let it rot: the table can now
    /// also change because somebody edited the file, and a change that arrived
    /// **from** the file has no write to make. What it does owe is the other
    /// two, which is why they are [`Self::adopt_profile_table`] and are called
    /// from both.
    pub(crate) fn store_profiles(&mut self) -> Result<()> {
        self.app.profiles_store.store(profiles::to_file());
        self.adopt_profile_table(TablePresentation::Now)
    }

    /// The two of those three that a table which arrived **from** the file owes
    /// as well (§7.1.6c-6d).
    ///
    /// `reread_profiles` has no write to make — the file is where its table came
    /// from — and everything else `store_profiles` does it owes for the same
    /// reasons, which is why they are one call rather than two lists that have
    /// to be kept in step.
    ///
    /// **The programs are asked for, not probed here** (T-PROGRAMS-REFRESH): every row that is
    /// still there and still names the same program keeps its answer, a new or re-pointed row is
    /// unknown until the program walk answers it, and the walk is asked now.
    fn adopt_profile_table(&mut self, presentation: TablePresentation) -> Result<()> {
        self.app.profile_programs = self.app.profile_programs.carried_into_live_table();
        self.ask_the_program_walk(programs_lane::Trigger::TableChanged);
        shell_integration::begin_powershell_preparation_for(&self.app.profile_programs);
        self.app.first_run_attempted = false;
        if presentation == TablePresentation::OwedToTheTurn {
            return Ok(());
        }
        self.publish_frame(FrameTrigger {
            occurred_at: Instant::now(),
            source: FrameSource::Expose,
        })
    }

    /// **Ask the program walk again** (T-PROGRAMS-REFRESH) — over the live table, the rows the
    /// default's rule reads first. Never waits: the answer comes back through
    /// `AppEvent::ProgramsAnswered`.
    pub(crate) fn ask_the_program_walk(&self, trigger: programs_lane::Trigger) {
        programs_lane::request(
            trigger,
            &self.app.settings_store.loaded().default_profile,
            &[],
        );
    }

    /// The program rows this window's open menus show, by what each is about — taken before an
    /// answer re-lays them out.
    pub(crate) fn shown_program_rows(&mut self) -> ShownProgramRows {
        ShownProgramRows {
            pane: self
                .pane_menu_layout()
                .filter(|layout| layout.submenu_kind() == Some(profiles::PaneMenuRow::SplitWith))
                .map(|layout| layout.submenu_items().to_vec())
                .unwrap_or_default(),
            term: self
                .term_menu_layout()
                .map(|layout| layout.submenu_items().to_vec())
                .unwrap_or_default(),
        }
    }

    /// **This window's share of a program walk's answer** (T-PROGRAMS-REFRESH), taken on its turn
    /// from its seat in `App::program_news`: the panes in birth the answers now decide are born;
    /// and when the answer moved something, the menus that list programs are relit
    /// ([`Self::relight_program_menus`]), the Git pages asked again when git moved, and the
    /// chrome — every list of programs it draws — rebuilt from the answer.
    pub(crate) fn take_program_news(
        &mut self,
        shown: &ShownProgramRows,
        news: ProgramNews,
    ) -> Result<()> {
        let told = self.app.program_news.take(self.window_id());
        if !told.contains(&MachineNews::Programs) {
            return Ok(());
        }
        self.land_births()?;
        if !news.any() {
            return Ok(());
        }
        if news.git {
            self.reask_git_pages();
        }
        self.relight_program_menus(shown);
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **Every menu that lists programs, relit after the rows moved under it** (owner ruling
    /// 2026-10-04): the menus always take the new answer, whether the pointer is in them or not;
    /// a highlight the pointer lit is the row under the pointer now, and one the keyboard lit
    /// follows its profile ([`profiles::relit`]). A press acts on the row it lands on in the
    /// layout just drawn, so the lit row and the acted-on row are one.
    pub(crate) fn relight_program_menus(&mut self, shown: &ShownProgramRows) {
        let pointer = self.window.pointer_position;
        if self.window.profile_menu.is_open() {
            let over = pointer.and_then(|position| {
                let layout = self.profile_menu_layout()?;
                profiles::hit(
                    &layout,
                    &self.app.profile_programs,
                    self.app.recent.entries(),
                    position.x,
                    position.y,
                )
                .flatten()
            });
            self.window.profile_menu.set_hover(over);
        }
        if let Some(layout) = self
            .pane_menu_layout()
            .filter(|layout| layout.submenu_kind() == Some(profiles::PaneMenuRow::SplitWith))
        {
            let under = pointer.and_then(|position| {
                match profiles::pane_menu_hit(&layout, position.x, position.y) {
                    Some(profiles::PaneMenuHit::Submenu(at)) => Some(at),
                    _ => None,
                }
            });
            if let Some(menu) = self.window.pane_menu.as_mut()
                && let Some(profiles::PaneMenuHover::Submenu(at)) = menu.hover
            {
                menu.hover = profiles::relit(
                    Some(at),
                    menu.lit_by,
                    &shown.pane,
                    layout.submenu_items(),
                    under,
                )
                .map(profiles::PaneMenuHover::Submenu);
            }
        }
        if let Some(layout) = self.term_menu_layout() {
            let under = pointer.and_then(|position| {
                match profiles::term_menu_hit(&layout, position.x, position.y) {
                    Some(profiles::TermMenuHit::Submenu(at)) => Some(at),
                    _ => None,
                }
            });
            if let Some(menu) = self.window.term_menu.as_mut()
                && let Some(profiles::TermMenuHover::Submenu(at)) = menu.hover
            {
                menu.hover = profiles::relit(
                    Some(at),
                    menu.lit_by,
                    &shown.term,
                    layout.submenu_items(),
                    under,
                )
                .map(profiles::TermMenuHover::Submenu);
            }
        }
    }

    /// Say once, on the window, that `profiles.json` could not be used whole.
    ///
    /// [`Self::announce_keybindings_fault`]'s twin and for its reason: the
    /// fallback is invisible by construction — the profiles simply are the ones
    /// this build ships — so a user whose file was refused has no other way to
    /// find out.
    pub(crate) fn announce_profiles_fault(&mut self) -> Result<()> {
        let Some(fault) = self.app.profiles_fault.take() else {
            return Ok(());
        };
        self.toast(
            toast::ToastKind::Error,
            toast::ToastAnchor::Window,
            None,
            fault,
        )
    }

    /// Point "Default profile" at the profile called `id` (mock-up 7708-7712).
    ///
    /// Written to disk immediately, for the reason `apply_display_formulas`
    /// gives, and with the same one-line body — this is a preference and not a
    /// verb, so nothing is re-spawned, re-scanned or reopened. **What is already
    /// on screen does not move.** A tab is the shell it is running; changing what
    /// the `+` will start next is not a claim about the ones already started, and
    /// a setting that retro-actively converted live panes would be the same
    /// mistake as a leaf silently adopting the current default off disk.
    ///
    /// What *does* move within the frame is everything that merely *names* the
    /// default: the `+`'s tooltip and the picker's `default` hint both read
    /// [`Self::default_profile`] on each build rather than caching it, so a
    /// change is drawn on the next paint — mock-up 4293's `stripIds()` folding
    /// `state.defaultProfile` into the strip's rebuild key, arrived at by not
    /// having a cache to invalidate.
    ///
    /// The OS window title is deliberately *not* in that list. It is the active
    /// tab's name, whose last layer is the focused pane's own profile title
    /// ([`TabState::focused_profile_title`]) — the shell that is running, not the
    /// one that would be started next.
    pub(crate) fn apply_default_profile(&mut self, id: &str) -> Result<bool> {
        let mut settings = self.app.settings_store.loaded().clone();
        settings.default_profile = id.to_owned();
        if !self.app.settings_store.store(settings) {
            return Ok(false);
        }
        self.publish_frame(FrameTrigger {
            occurred_at: Instant::now(),
            source: FrameSource::Expose,
        })?;
        Ok(true)
    }

    /// **What a re-read of the file says**, taken on `AppEvent::DocumentsAnswered`:
    /// a file that will not parse leaves the table in force and raises one card
    /// (a file that changed is the storage pass's merge, whose door is
    /// [`Self::install_merged_profile_table`]).
    ///
    /// **What follows a change, and what deliberately does not.**
    ///
    /// * **The lists follow, because they are never held.** The Profiles page's
    ///   rows and the `Default profile` picker's options are derived in
    ///   `settings_content` from the table every time the dialog is built, so
    ///   installing a new table *is* refreshing them. The same is true of the
    ///   `˅` menu, the pane submenu and every tab drawing its profile's name:
    ///   `profiles::profile_revision` is in `LayoutKey`, so the widths measured
    ///   from those names are re-measured rather than reused.
    /// * **A session already running does not follow.** A profile is a birth
    ///   certificate and not a contract: the program and the environment of a
    ///   shell that is already up are in a process, and nothing on this side of
    ///   the pipe can re-argue them. What each pane *does* follow is its own
    ///   profile **by id**, and it follows it by construction now rather than by
    ///   a pass made here: a leaf holds the id, not a position in a table
    ///   somebody may have just reordered in a text editor. A pane whose row has
    ///   been removed from the file keeps its id, goes on running the shell it
    ///   started, and meets the standing answer for a profile that is gone — the
    ///   fallback, and never the reader's configured default — the next time it
    ///   is asked to start something (`startable_profile`).
    /// * **The editor sub-page keeps its draft and follows its subject**, for
    ///   the reason a scheme row follows its file: the reader is looking at the
    ///   thing that just changed, and a page that reseeded its fields would be
    ///   this window deleting what somebody is halfway through typing. So the
    ///   index is re-pointed at the same id, the text fields are not touched,
    ///   and the next keystroke writes the whole table back — the person typing
    ///   wins the field they are typing in, which is what "last writer wins"
    ///   means when one of the writers is a hand on a keyboard. When the id is
    ///   gone the page goes with it, exactly as it does when the row is deleted
    ///   from the dialog itself.
    /// * **No `Undo` card for a row that vanished.** `Undo` is the verb of a
    ///   deletion *this window* performed and the card exists to offer the way
    ///   back it took away; an editor's deletion is a fact, and its way back is
    ///   the file.
    pub(crate) fn take_profiles_news(
        &mut self,
        news: crate::document_request::ReadNews,
    ) -> Result<()> {
        match news.unreadable {
            // The colours-do-not-move ruling, one file over: what is in force
            // stays in force and one card says the file could not be read. The
            // reader is looking at their own half-typed JSON, and emptying their
            // profile list *because* of it would be the window fighting them.
            Some(true) => {
                if !std::mem::replace(&mut self.app.profiles_file_broken, true) {
                    self.toast(
                        toast::ToastKind::Error,
                        toast::ToastAnchor::Window,
                        None,
                        i18n::profiles_file_kept(persist::PROFILES_FILE_NAME),
                    )?;
                }
            }
            Some(false) => self.app.profiles_file_broken = false,
            None => {}
        }
        Ok(())
    }

    /// **The table the store's readers read, installed, and one card per entry
    /// the installer refused** — `report_skipped_schemes`' shape: a file with two
    /// bad rows is two things to fix. They are the same sentences startup
    /// prints, because it is the same reader reading the same file. The door of
    /// a storage pass's merge (`table_merge`), whose presentation — the dialog
    /// re-derived, the frame — is owed to the merge turn and made once after
    /// every pass.
    ///
    /// Answers whether the table in force moved (`profiles::profile_revision`
    /// advances only then): only a table that moved owes the turn a frame.
    pub(crate) fn install_merged_profile_table(&mut self) -> Result<bool> {
        let revision = profiles::profile_revision();
        let faults = self.install_profile_table(TablePresentation::OwedToTheTurn)?;
        let moved = profiles::profile_revision() != revision;
        for fault in faults {
            let sentence = i18n::profile_entry_fault(&fault);
            crate::diagnostics::stderr_line(format!(
                "BT_PERSIST {}: {sentence}",
                persist::PROFILES_FILE_NAME
            ));
            self.toast(
                toast::ToastKind::Error,
                toast::ToastAnchor::Window,
                None,
                sentence,
            )?;
        }
        Ok(moved)
    }

    /// **Put the table the store now holds in force**, and answer the entries it
    /// could not honour — the half of [`Self::take_profiles_news`] that follows a
    /// document which changed, and the half an import's `profiles` part goes
    /// through (0.4.4 ticket 05), so a table arriving in an exported file and a
    /// table arriving by a hand edit are put in force by one function.
    pub(crate) fn take_profile_table(&mut self) -> Result<Vec<profiles::ProfileFault>> {
        self.install_profile_table(TablePresentation::Now)
    }

    /// [`Self::take_profile_table`], with its presentation made `now` or owed to
    /// a merge turn that presents once after every pass.
    fn install_profile_table(
        &mut self,
        presentation: TablePresentation,
    ) -> Result<Vec<profiles::ProfileFault>> {
        // Taken by id *before* the table moves, because after it has moved
        // there is nothing left to ask: an index means whatever the new table
        // says it means.
        let editing = self
            .window
            .settings
            .editor()
            .map(|editor| profiles::id(editor.index));
        // **Nothing to re-point on the panes** (T-PROFILE-TABLE-MOVE). There used
        // to be a capture of every leaf's id here and a second pass putting the
        // new positions back on them, and it was the only by-id re-resolution in
        // the product — which is why every *other* way the table moves (this
        // dialog's own `Move up`, `Delete`, `Duplicate`, `Undo`) left the panes
        // naming whichever row had slid into their slot. A leaf holds the id now,
        // so a table that moves cannot move a pane's profile at all, and the loop
        // that used to heal one door of four is a loop with nothing left to do.
        let faults = profiles::install(self.app.profiles_store.loaded());
        // What the next press is measured against is the table now in force: a
        // row the installer refused stays in the document and out of it.
        self.app.profiles_store.project(profiles::to_file());

        if let Some(id) = editing {
            match profiles::table().position_of_id(&id) {
                Some(index) => {
                    if let Some(editor) = self.window.settings.editor_mut() {
                        editor.index = index;
                    }
                }
                None => self.window.settings.close_editor(),
            }
        }
        // A row menu names a row by its index and the rows have just moved under
        // it; there is no id to follow it by, because it is not a place — it is
        // a gesture, and the gesture was made against a list that is gone.
        self.window.settings.close_row_menu();
        if presentation == TablePresentation::Now {
            // The dialog may be standing on a page, a row or a picker that the
            // new table does not have. Same call the verbs of this dialog make
            // after they move the list, for the same reason — and **before** the
            // frame below, because the frame is what draws the ring. A merge
            // turn makes the same call once, after every pass.
            let (rows, shortcuts, profile_lines, scheme_files, values) = self.settings_content();
            let content =
                self.settings_dialog(&rows, &shortcuts, &profile_lines, &scheme_files, &values);
            self.window.settings.keep_focus_reachable(content);
        }
        self.adopt_profile_table(presentation)?;
        Ok(faults)
    }

    /// **The column this menu hangs inside and the places it would offer** — or
    /// `None`, which means it draws nothing.
    ///
    /// [`Self::preview_menu_stand`]'s sentence for the root menu, and the same
    /// two readers: the layout below and [`Self::popups_up`]. The anchor is not
    /// among the answers because this one's anchor cannot vanish — the button
    /// falls back to the caption it wraps — so what is left to decide is whether
    /// the column is on the glass at all and whether there is anywhere to go.
    pub(in crate::runtime) fn root_menu_stand(
        &self,
        seat: SeatId,
    ) -> Option<([f32; 4], Vec<profiles::RootChoice>)> {
        let is_a_column =
            self.seat_layout.rects.iter().any(|placement| {
                placement.id == seat && placement.kind == bt_layout::SeatKind::Files
            });
        if !is_a_column {
            return None;
        }
        let rect = seats::full_pane_rect(&self.seat_layout, seat)?;
        let choices = self.root_choices(seat);
        (!choices.is_empty()).then_some((rect, choices))
    }

    /// The root menu's box this frame, or `None` when it is shut.
    ///
    /// **Laid out against the live head, every frame** (E59/E60). The menu
    /// floats over the panes while its anchor lives inside one, and a pane that
    /// moved — a divider dragged, a sibling closed, the window resized — leaves
    /// a menu pointing at where its button used to be. Re-deriving it from the
    /// current layout is the fix the mock-up arrived at after the same bug three
    /// times, and it makes the second half free: an anchor that has gone folds
    /// the menu instead of measuring a rectangle that is no longer anywhere.
    pub(in crate::runtime) fn root_menu_layout(&mut self) -> Option<profiles::RootMenuLayout> {
        let seat = self.window.root_menu.seat()?;
        let (rect, choices) = self.root_menu_stand(seat)?;
        let scale = self.window.renderer.scale_factor() as f32;
        let names = self.files_names();
        let widths = self.measure_files_names(&names);
        let head = seats::pane_head_geometry(
            rect,
            bt_layout::SeatKind::Files,
            self.seat_layout.seat_is_on_stage(seat),
            false,
            scale,
        );
        // **The button when the head seats one, else the caption it wraps** —
        // [`Self::preview_menu_stand`]'s rule, for the other menu that hangs off
        // a name: a column narrowed under an open menu loses the button
        // (`seats::files_root_box` gives it up rather than drawing half of it),
        // and a menu that folded there would be a window keeping the keyboard
        // over an empty glass.
        let anchor = seats::files_root_box(&head, scale, widths.get(&seat).copied().unwrap_or(0.0))
            .unwrap_or(head.title);
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
        let mut measure = |text: &str, size: f32| renderer.measure_chrome_text(gpu, text, size);
        Some(profiles::root_menu_layout(
            anchor,
            (width as f32, height as f32),
            scale,
            &choices,
            &mut measure,
        ))
    }

    /// The button on the head: open the menu here, or shut it if it is already
    /// here (E57).
    pub(in crate::runtime) fn toggle_root_menu(&mut self, seat: SeatId) -> Result<()> {
        // A popup opening closes whatever else was up, and it has to be the
        // opener that does it: E61's judgement is that mutual exclusion cannot
        // be left to a press falling through, because every opener stops its own
        // press from travelling.
        self.close_popups_except(Popup::Root);
        self.window.root_menu.toggle(seat);
        // **The shells' folders are asked once per look too** (T-CWD-FROM-PROCESS): the rows
        // naming where a terminal stands are taken here, as the menu opens, and the frames that
        // lay it out read what was taken.
        if self.window.root_menu.seat().is_some() {
            self.window.root_menu_shell_folders =
                self.shell_folders_for_the_root_menu(&crate::pane_folder::SystemProcessFolders);
        }
        // **The disk is asked once per look** (user ruling 2026-09-05). The
        // remembered folders are the only rows on this list that can name
        // somewhere that has gone, and "has it gone" is a question about the
        // machine now rather than about what happened — so it is asked here,
        // where the reader is about to read the answer, and not in the store,
        // which would then be a memory that changed by itself. Once per gesture
        // and not once per frame: a menu that stat'ed a dead network share
        // sixty times a second would hang the window it is drawn on.
        self.app
            .recent_folders
            .refresh(&|path| std::fs::metadata(path).is_ok_and(|meta| meta.is_dir()));
        // Pressing the head is also how you say "type here", and the column is
        // somewhere you can type — so the button lends the keyboard exactly as
        // the tree below it does, ringless for the same reason: it is a press.
        self.set_files_keyboard(Some(seat), FilesFocusArrival::Pointer);
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    pub(in crate::runtime) fn close_root_menu(&mut self) -> Result<bool> {
        if !self.window.root_menu.close() {
            return Ok(false);
        }
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// **The folders the root menu offers as "a terminal is here"**, read once as it opens
    /// (T-CWD-FROM-PROCESS): every terminal pane of the tab in front of you, each through
    /// [`ShellSession::folder`] — its report, else its shell process's folder, else where it was
    /// opened.
    ///
    /// The shells' folders are read here rather than in `profiles` because that is where the
    /// sessions are: red line L1's argument, one layer up. Every pane of the tab in front of you
    /// gets a say, not only the focused one — "a terminal is here" is true of all of them, and the
    /// whole point of the list is to name the places you are already standing.
    fn shell_folders_for_the_root_menu(
        &self,
        door: &dyn pane_folder::ProcessFolders,
    ) -> Vec<String> {
        let tab = &self.window.tabs[self.window.active_tab];
        tab.seats
            .terminals()
            .iter()
            .filter_map(|seat| tab.sessions.get(seat))
            .filter_map(|pane: &crate::TerminalPane| pane.session.folder(door).into_folder())
            .map(|cwd| cwd.display().to_string())
            .collect()
    }

    /// The places this column could be pointed at (E54): its own root, the home folder, the
    /// shells' folders the menu took as it opened ([`Self::shell_folders_for_the_root_menu`]) and
    /// the remembered folders, the kept ones first.
    pub(crate) fn root_choices(&self, seat: SeatId) -> Vec<profiles::RootChoice> {
        let tab = &self.window.tabs[self.window.active_tab];
        // Taken when the menu opened ([`Self::shell_folders_for_the_root_menu`]): the menu is
        // laid out every frame it is up, and a pane's folder is read on an ask, not per frame.
        let cwds = &self.window.root_menu_shell_folders;
        let home = profiles::home_directory(&bt_pty::SystemShellEnvironment)
            .map(|home| home.display().to_string());
        // The remembered folders come from the application and not from this
        // window, which is the whole of "every window offers the same list":
        // there is one store, and a window's root menu is a view of it.
        let found = profiles::root_choices(
            &tab.files_state(seat).root,
            home.as_deref(),
            cwds,
            self.app.recent_folders.entries(),
        );
        // **What the user said to keep goes on top** (user ruling 2026-08-19).
        // Applied here rather than inside `root_choices` because that function
        // answers "what did this window find", which is a question about shells
        // and a home directory; what somebody chose to keep is a different
        // question with a file behind it, and folding the two would make the
        // pure one need a store.
        profiles::apply_pins(
            found,
            &self.app.pins_store.targets(bt_persist::PinKind::Folder),
        )
    }
}

/// The same walk, keeping the answer to "which layer won?" that
/// [`crate::display_title`] throws away.
///
/// One function with two readers rather than two functions agreeing: the tab's
/// tooltip states the provenance out loud (M140, mock-up 4197-4199), and a
/// second walk of the same stack would be a second set of precedence rules to
/// keep in step — including the sanitiser's fall-through, which is exactly the
/// subtlety a copy would lose. `None` is the fourth layer, which is nobody's
/// claim: the profile's own name is what a tab is called when no one has said
/// anything about it, and it has no provenance to report.
/// **Which button the profile picker hangs off** — the fifth reader of the one
/// fact [`super::tooltips::tab_surface_tip_boxes`]'s doc lists four readers of, and the first one
/// that got it wrong in a way nothing could see.
///
/// The rule is one sentence: **ask the column first, and if it answered that is
/// the answer**; only a window with no focus column falls through to the two
/// ordinary surfaces, where a vertical layout hangs the menu off the rail and a
/// horizontal one off the strip. `None` means there is no button on screen to
/// hang it off at all, which is a real state — a vertical layout whose rail is
/// not being drawn — and not a failure.
///
/// **Pure, and that is the fix.** The live version computed the column's answer
/// and then wrote `self.rail_geometry_now(now)?` on the way to a fallback it was
/// never going to use: in focus mode `seats::rail_geometry` answers `None` by
/// design, so the `?` returned out of the whole function and the picker's layout
/// came back `None` while its state said open. The chevron flipped to `^`,
/// `refresh_overlay` drew nothing, the press router had no rectangles to hit —
/// a dead switch you could not even click away, in exactly one configuration
/// (focus mode over a vertical rail). Precedence expressed as data cannot make
/// that mistake, because there is no early return between the two answers.
pub(crate) fn profile_menu_anchor(
    focus_column: Option<&seats::FocusRailGeometry>,
    rail: Option<&seats::RailGeometry>,
    strip_new_tab_menu: [f32; 4],
    state: seats::RailState,
) -> Option<([f32; 4], profiles::MenuSide)> {
    // **The side is not decided here** (§7.1.6e, 2026-08-20). Which way the
    // picker hangs is a fact about the posture and is answered by
    // `RailState::profile_menu_side`, because the `˅` itself and the tween that
    // turns it need that same fact without needing a rectangle — and three
    // spellings of one precedence is how the chevron came to point at a menu
    // that was somewhere else. What is left here is the half only this function
    // wants: *which box*.
    let side = state.profile_menu_side()?;
    // **And neither is the precedence** (§7.1.6e″, 2026-08-25). *Which* of the
    // three surfaces holds the `+` is [`tab_surface`]'s one sentence, for the
    // reason the side is `profile_menu_side`'s: [`popup_owner`] needs that same
    // answer without needing a rectangle, and two spellings of one precedence is
    // how the menu and the panel it belongs to came to disagree about which
    // button they were talking about. What is left here is the half only this
    // function wants: *which box*.
    let anchor = match tab_surface(focus_column.is_some(), state.layout) {
        // §7.1.6b′: the focus column keeps the panel's `+` and its `˅`, and
        // `hit_focus_rail` answers `NewTabMenu` for it — so in focus mode the
        // button that opened this menu is not the one either arm below
        // describes.
        TabSurface::FocusColumn => focus_column.map(|column| column.new_tab_menu),
        // Q181: a parked rail has no chevron — 28px of it would leave the `+`
        // nothing — so the `+` is what the menu hangs off there. The two share a
        // right edge and a top, so the menu does not jump when the panel slides
        // open and the chevron reappears.
        TabSurface::Rail => rail.map(|rail| rail.new_tab_menu.unwrap_or(rail.new_tab)),
        TabSurface::Strip => Some(strip_new_tab_menu),
    }?;
    Some((anchor, side))
}

/// **When a new profile table is presented**: at once, or owed to a merge turn
/// that presents once after every pass (`Runtime::merge_documents`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TablePresentation {
    Now,
    OwedToTheTurn,
}
