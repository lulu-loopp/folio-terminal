//! **The session domain façade** (roadmap row A15, bounded in 0.5.0 by Q37; the remote-seam
//! note's "SD", `docs/plans/design/remote-seam-2026-09-27.md` §2.2): one terminal session's
//! mechanics — its shell's life and pseudoconsole, its terminal model, the drain of its output,
//! the detection of its exit, its one ordered resize — owned by [`ShellSession`] and written
//! only through its methods.
//!
//! The fields are private to this module, so the compiler holds the rule the ownership census
//! measures (`bt-source`'s `the_session_facade_is_the_only_writer_of_its_mechanics`): no caller
//! outside writes, or lends mutably, any of them. Reads go through named accessors, and every
//! write is a named operation here. A part that writes through a shared reference — the
//! pseudoconsole, a birth's typed bytes, the paste hold, an input target, the wake — is not lent
//! even for reading: the product asks an observation of it or an operation on it. The façade runs on the window thread, where its callers
//! are (the window-thread adapter is the window's roads calling it); it has no admission queue
//! for typed input (C2's, with `pane_send` in 0.5.1), it holds no view binding (the seat, the
//! tab and the window stay [`TabState::sessions`]'s and [`TerminalPane::view`]'s), and it adds
//! no door: births, resizes, retirements and the exit probe go through the doors they used
//! before.

use super::*;

/// One shell, and everything that is true of that shell and nothing else.
///
/// A tab used to *be* one of these. U12 splits the two apart: a tab is a strip
/// entry with a layout tree, and every Terminal leaf of that tree owns one of
/// these — its own ConPTY, its own screen, its own projection, its own idea of
/// how many columns it has.
///
/// Nothing in here knows its own `SeatId`. The mapping lives in
/// [`TabState::sessions`], which is what keeps red line L1 intact from the other
/// direction: the layout tree carries no session, and the session carries no
/// seat, and `bt-app` — the one crate allowed to know both — holds the pairing.
pub(crate) struct ShellSession {
    /// **This pane's shell, in the one phase it is in** — the ownership contract's M6
    /// (`docs/plans/design/ownership-contract-2026-10-11.md` §3.3; ticket O-4b): a shell being
    /// born (its program rows, its locale or its pseudoconsole answered later,
    /// T-PROGRAMS-REFRESH and T-BIRTH-OFF-WINDOW), running, exited, falling back in place after
    /// a silent birth death, kept with its face, or none. Written only by its transitions. See
    /// [`ShellLife`].
    life: ShellLife,
    foreground_program_cadence: foreground_program::Cadence,
    /// **This shell's last process folder read** (T-CWD-FROM-PROCESS), and the moment it was made
    /// at — read on an ask when the shell has reported no folder, and asked again only after the
    /// shell has written something. See [`pane_folder`].
    process_folder: pane_folder::ProcessFolderMemo,
    /// **Which window this shell nudges when it has spoken** — see [`LeafWake`]. **Transport debt
    /// until O-6** (ownership contract 2026-10-11, revision (b)3; marked 2026-10-27 by
    /// T-CONTRACT-M8, debt D-1): which window to nudge is a fact about where the session is shown,
    /// so its owner is the binding — today [`TabState::sessions`] and the commit of
    /// `FolioApp::transfer_tab`, the one door that rebinds it — and not the session. It sits on the
    /// session record because the reader thread was handed this cell once, at spawn, and the cell
    /// is where "which window" may change. O-6's registry routes the wake instead. It does so either
    /// by one `LeafWake` per session rebound to the window of its sizing view, or by one
    /// application-wide wake whose drain asks the registry which windows show the session. `Some`
    /// from the moment a shell is asked for until the pane is left without one (`Kept`); `None` for
    /// a pane with no reader thread (`Deciding`, `Shellless`, a `BT_PROBE_INPUT` pane).
    wake: Option<Arc<LeafWake>>,
    /// **The facts of this pane's launch** — the ownership contract's M5
    /// (`docs/plans/design/ownership-contract-2026-10-11.md` §3.3; ticket O-4a). Written when
    /// the shell is started and read for the rest of its life; nested, so they travel with the
    /// leaf exactly as the fields did when they stood here. See [`LaunchFacts`].
    launch: LaunchFacts,
    /// **Something to be typed into this shell as soon as it has a prompt**, and whether it is to
    /// be submitted (§7.54e ④ and ⑤).
    ///
    /// Two arrivals and one field, because they are one act at two settings of one switch: a
    /// pinned summoned tab's remembered command, which is typed and left standing, and the startup
    /// command, which is typed and run. See `quake::typed_into_a_prompt`, which is where that
    /// switch lives and is the only place bytes are made out of either.
    ///
    /// **It waits for a prompt rather than being written at birth.** A shell behind a ConPTY will
    /// take bytes before it has drawn anything, and what a reader would then see is their command
    /// echoed into the middle of a login banner — or swallowed by a shell that was still reading
    /// its profile. `OSC 133;B` is the shell saying *I am reading a line now*, which is exactly the
    /// moment this is for, and it is why the third rung needs shell integration at all.
    ///
    /// Spent once, by [`Self::drain_shell_output`]: a second write would be a second copy of the command.
    /// Written only through [`Self::queue_typing`] and [`Self::take_typing`].
    pending_typing: Option<(String, bool)>,
    session: DualPlaneSession,
    /// **This pane's attention account** — the ownership contract's M7
    /// (`docs/plans/design/ownership-contract-2026-10-11.md` §3.3; ticket O-4a): the ledger, the
    /// bell's edge, the credentials' clock and the capability, nested so they have the leaf's
    /// own lifetime and travel with it exactly as the fields did when they stood here. See
    /// [`AttentionAccount`].
    attention: AttentionAccount,
    /// **Whether a road that ends this pane has already given its place up**
    /// ([`runtime::panes::end_leaves_of`]).
    ///
    /// Set by that walk and read by nothing else. A window closed and then retired by a quit
    /// before it is reaped is walked twice, and the ledger answers a second
    /// [`attention::Event::LeafGone`] silently, so only this tells the second walk that the pane
    /// has already ended.
    attention_ended: bool,
    /// **The command-marks revision the registry was last told** (C1; the note's §2.6, adapter
    /// 8): the drain tells the registry this shell's marks again only when they have moved since
    /// ([`bt_term::DualPlaneSession::command_marks_revision`]). The agent the pane runs — its runs,
    /// the record they compose, the resume it was born as — is the registry's, per child
    /// (`bt_workbench::session`'s run state; A3c).
    marks_told: u64,
    /// **This pane's agent's turns, as its blue dot reads them** (0.4.10 plan row 75): for a pane
    /// whose agent's hooks are heard, "finished" is a turn's end and not the bytes it draws. See
    /// [`agent_turns::TurnAccount`].
    turn_account: agent_turns::TurnAccount,
    grid: GridSize,
    conpty_grid: GridSize,
    pending_pty_resize: Option<PendingPtyResize>,
    pending_psreadline_resize_reanchor: bool,
    /// **The last command this shell was seen to finish** — the newest of its
    /// marks carrying an `OSC 133;D` (R31's third invalidation moment).
    ///
    /// An identity and not a count, and the difference is a real bug avoided:
    /// the ledger *retires* marks whose lines are deleted
    /// (`CommandMarkLedger::retire`), so the number of finished marks can fall
    /// as well as rise, and a counter would then sit above the ledger and go
    /// deaf for as many commands as had been retired. Ids are monotonic and
    /// never reused, so "is the newest finished mark newer than the one I last
    /// saw" survives any amount of retirement — a retired newest simply makes
    /// the answer *no* until a genuinely new command ends.
    ///
    /// Kept beside `output_revision` and for the same reason: every leaf is
    /// drained on every turn, so this is the one place a shell nobody is watching
    /// is heard, and the frame path could never answer for it.
    ///
    /// A shell with no integration installed — Command Prompt, a PowerShell whose
    /// profile never loaded ours — emits no markers and leaves this `None`
    /// forever. That is the honest answer and not a gap to be filled by guessing
    /// at prompt-shaped lines; what covers those panes is the window-focus
    /// trigger, the kernel's own change notifications and the masthead's button.
    last_finished_command: Option<bt_term::CommandMarkId>,
    /// **This pane has a command rail, and has had one since its shell's first
    /// mark** (owner, 2026-09-23: decoration never covers text).
    ///
    /// The terminal grid leaves room for the rail's resting band whenever this
    /// is true ([`cmdrail::terminal_grid_for`]), so the answer has to be one that
    /// does not move under the pane, or every change of it is a resize — a
    /// reflow of the shell, or of the TUI in front of it. So it is not the
    /// rail's per-frame stack: it turns true at the first `OSC 133` mark the
    /// ledger records, which is the first prompt of an integrated shell and the
    /// one moment the screen is nearly empty, and it stays true for the rest of
    /// the leaf's life. **Including on the alternate screen**, where
    /// [`cmdrail::host_rect`] hides the rail: the room stays, so opening and
    /// closing `vim` never resizes anything; and including after a `clear` has
    /// retired every mark. At most one grid change per pane lifetime, then.
    ///
    /// A shell that never sends a mark — `cmd.exe` without its prompt, a program
    /// run bare, a WSL shell without the init file — never sets it and keeps the
    /// grid it always had. A pane is born `false`: the ledger is not restored,
    /// so a revived pane earns its rail at its first prompt like any other.
    ///
    /// One owner: [`ShellSession::hear_first_mark`], asked in [`Self::drain_shell_output`]
    /// where every leaf's bytes pass. It travels with the struct, so a pane torn
    /// out into its own tab keeps it.
    has_rail: bool,
    /// How much this shell has said, counted by [`runtime::output_revision`].
    ///
    /// Kept here rather than read off the session because the question is
    /// bt-app's, not bt-term's: the session counts the frames it published, and
    /// only the focused pane of the tab on screen ever publishes any. Every leaf
    /// is drained on every turn, so this is the one counter that moves for a
    /// shell talking in a pane nobody is watching — which is the only shell an
    /// unread badge was ever for.
    output_revision: u64,
    /// How much of that had reached the glass the last time this leaf's cells
    /// were painted — the whole of what "unread" is measured against.
    ///
    /// Per leaf because output is per shell, and two shells count their own. The
    /// tab's badge is the aggregate of these (D34: the tab takes its loudest
    /// member's claim), not a separate tally.
    ///
    /// Written only through [`Self::mark_seen`], which keeps the larger of what it holds and
    /// what a view reports, so a pane's unread count never goes backwards.
    last_seen_revision: u64,
    /// **A multi-line paste aimed at this shell, waiting for the card's answer** (0.4.4 ticket
    /// 02) — `None` on every pane but the one the card is asking about.
    ///
    /// Here and not on the window because it is text promised to *this process*, so it dies
    /// with it. A restarted shell is a new `ShellSession`, a closed pane or tab drops this one,
    /// and either way the question is gone with the shell it was about. Written by
    /// `stage_paste`; read by the card's layout, draw and hit; taken by the card's answer.
    pending_paste: Option<PendingPaste>,
    /// **The person's input to this pane, held behind a paste it is owed** (`clipboard_lane`):
    /// `Some` from the paste's press until its answer is spent — or, when the answer raised the
    /// paste card, until the card is answered — and released to the shell then, in its order.
    /// On the leaf for [`Self::pending_paste`]'s reason: a closed pane takes it with it.
    paste_hold: Option<clipboard_lane::PasteHold>,
}

impl ShellSession {
    /// **A session as its pane is born**: shellless, its terminal built and told the pane's
    /// switches, its launch facts decided, nothing marked, pasted, told or rung yet.
    pub(crate) fn born_with(
        session: DualPlaneSession,
        wake: Option<Arc<LeafWake>>,
        launch: LaunchFacts,
        pending_typing: Option<(String, bool)>,
        grid: GridSize,
    ) -> Self {
        Self {
            wake,
            life: ShellLife::shellless(),
            foreground_program_cadence: foreground_program::Cadence::default(),
            process_folder: pane_folder::ProcessFolderMemo::default(),
            launch,
            pending_typing,
            session,
            attention: AttentionAccount {
                // No bell has rung yet.
                bell_reported: false,
            },
            attention_ended: false,
            // Nothing marked yet, so nothing told.
            marks_told: 0,
            // Told what it is born as by `create_leaf_session`, once the birth is decided: a resume
            // is bound from birth, any other pane at its agent's first turn.
            turn_account: agent_turns::TurnAccount::default(),
            grid,
            conpty_grid: grid,
            pending_pty_resize: None,
            pending_psreadline_resize_reanchor: false,
            last_finished_command: None,
            // Its shell has not said anything yet, let alone marked a prompt.
            has_rail: false,
            output_revision: 0,
            last_seen_revision: 0,
            // Nothing has been pasted into a shell that has just started.
            pending_paste: None,
            paste_hold: None,
        }
    }

    /// **A paste into this pane** ([`runtime::paste_body`]): spelled for the shell's
    /// paste mode, the view's selection settled, and the bytes offered behind the paste this
    /// pane is still owed, or where [`Self::input_target`] says.
    pub(crate) fn paste(
        &mut self,
        projection: &mut ViewportProjection,
        body: PasteBody<'_>,
        what: &'static str,
    ) -> Result<PtyInput> {
        let target = match &self.paste_hold {
            Some(hold) => PtyTarget::BehindAPaste(hold),
            None => PtyTarget::of(self.life.pty(), self.life.birth()),
        };
        runtime::paste_body(&mut self.session, projection, body, |bytes| {
            runtime::offer_pty_input(target, bytes, what)
        })
    }
}

/// **The façade's reads** (A15): each fact of the session lent for reading, never for writing.
/// A caller that needs to change one asks for the operation by its name below; there is no
/// mutable accessor.
impl ShellSession {
    /// The terminal model, [`DualPlaneSession`], for reading. Nothing reached through it writes:
    /// the protocol replies are drained with `&mut` ([`DualPlaneSession::take_pty_writes`]), which
    /// only the façade's own drain holds.
    pub(crate) fn terminal_model(&self) -> &DualPlaneSession {
        &self.session
    }

    /// The shell's life — its phase and, inside it, the pseudoconsole — for a test to read. Not
    /// lent to the product: `PtySession` writes, resizes and drains through `&self`, so a shared
    /// reference to it is a write; the product asks [`Self::has_shell`] and its neighbours.
    #[cfg(test)]
    pub(crate) fn shell_life(&self) -> &ShellLife {
        &self.life
    }

    /// The facts of the shell's launch.
    pub(crate) fn launch_facts(&self) -> &LaunchFacts {
        &self.launch
    }

    /// The grid the pane's view last proposed.
    pub(crate) fn proposed_grid(&self) -> GridSize {
        self.grid
    }

    /// The grid the pseudoconsole was last told.
    pub(crate) fn conpty_grid(&self) -> GridSize {
        self.conpty_grid
    }

    /// Whether a released resize still owes the PowerShell prompt its re-anchoring chord.
    #[cfg(test)]
    pub(crate) fn pending_psreadline_resize_reanchor(&self) -> bool {
        self.pending_psreadline_resize_reanchor
    }

    /// How much this shell has said ([`runtime::output_revision`]).
    pub(crate) fn revision_of_output(&self) -> u64 {
        self.output_revision
    }

    /// How much of it a view has reported painting ([`Self::mark_seen`]).
    pub(crate) fn last_seen_revision(&self) -> u64 {
        self.last_seen_revision
    }

    /// The agent's turns, as the pane's blue dot reads them.
    #[cfg(test)]
    pub(crate) fn turn_account(&self) -> &agent_turns::TurnAccount {
        &self.turn_account
    }

    /// The window this shell nudges when it has spoken, for a test to read (the product rebinds
    /// it through [`Self::rebind_wake`]: `LeafWake::rebind` writes through `&self`).
    #[cfg(test)]
    pub(crate) fn leaf_wake(&self) -> &Option<Arc<LeafWake>> {
        &self.wake
    }

    /// The pane's own edge on its terminal's bell.
    pub(crate) fn attention_account(&self) -> &AttentionAccount {
        &self.attention
    }

    /// Whether a road that ends this pane has already given its place up.
    pub(crate) fn attention_ended(&self) -> bool {
        self.attention_ended
    }

    /// The multi-line paste waiting for the card's answer, if this pane is the one asked about.
    pub(crate) fn pending_paste(&self) -> &Option<PendingPaste> {
        &self.pending_paste
    }

    /// The cadence of this shell's foreground-program reads.
    #[cfg(test)]
    pub(crate) fn foreground_program_cadence(&self) -> &foreground_program::Cadence {
        &self.foreground_program_cadence
    }

    /// Whether the pane has had a command rail since its shell's first mark.
    #[cfg(test)]
    pub(crate) fn has_rail(&self) -> bool {
        self.has_rail
    }

    /// The line owed to this shell's next prompt, for reading.
    #[cfg(test)]
    pub(crate) fn pending_typing(&self) -> &Option<(String, bool)> {
        &self.pending_typing
    }

    /// The resize waiting for its quiet moment.
    #[cfg(test)]
    pub(crate) fn pending_pty_resize(&self) -> &Option<PendingPtyResize> {
        &self.pending_pty_resize
    }
}

impl ShellSession {
    /// **Where this pane stands, for a shell that is to be started in its place** — `Restart
    /// shell`, `Duplicate pane` and every split, `Duplicate tab` (`docs/M2-restart-shell-contract.md`
    /// §1.1; `docs/DESIGN.md` §7.1.4's ladder: the last OSC 7 report, else the folder the shell was
    /// put down in, else `HOME`).
    ///
    /// The first rung is the shell's report. The second is [`Self::spawn_place`], which only the
    /// spawn knew and which already has `HOME` folded into it, so a pane opened by `New terminal in
    /// folder…` or split off into a folder, whose shell never reported, is started again in that
    /// folder rather than at its profile's default.
    ///
    /// The session save (`TabState::term_leaf`) writes this ladder. The verbs that start a shell
    /// read [`Self::place_where_the_pane_stands`], which puts the shell process's folder between
    /// the two rungs (T-CWD-FROM-PROCESS): a save is no person's ask, so it reads no process.
    ///
    /// A WSL pane put down at its shell's own home holds the mark `~` as its place and hands `~`
    /// on; `profiles::place_for` reads a place equal to the profile's home mark as the shell's
    /// home, so the next shell is put down at its home with the mark set (round 2). A folder that
    /// has since stopped being a directory is answered by `profiles::spawn_place`, which every one
    /// of these spawns goes through.
    pub(crate) fn place_for_a_new_shell(&self) -> Option<PathBuf> {
        self.session
            .working_directory()
            .map(Path::to_path_buf)
            .or_else(|| self.launch.spawn_place.clone())
    }

    /// **Where this pane stands for a verb that starts a shell from it** (T-CWD-FROM-PROCESS):
    /// [`Self::folder`]'s answer when it is the shell's report or its process's folder — read
    /// once, for this one action — and otherwise what [`Self::place_for_a_new_shell`] answered
    /// before: the folder the shell was put down in. An unknown folder says nothing new here; the
    /// verb starts where it always did.
    pub(crate) fn place_where_the_pane_stands(
        &self,
        door: &dyn pane_folder::ProcessFolders,
    ) -> Option<PathBuf> {
        match self.folder(door) {
            pane_folder::PaneFolder::Reported(folder)
            | pane_folder::PaneFolder::Process(folder) => Some(folder),
            pane_folder::PaneFolder::Opened(_) | pane_folder::PaneFolder::Unknown(_) => {
                self.place_for_a_new_shell()
            }
        }
    }

    /// **What the `+` and a picker row carry from this pane**: where it stands — its reported
    /// folder, else its shell process's folder — always **carried**: a new tab beside a pane keeps
    /// the profile's starting rule whatever the pane was born in (coordinator's ruling
    /// 2026-10-05), and a pane whose folder nobody can say carries none, as one that never
    /// reported always did. Only the verbs that start a shell *in this pane's place* read
    /// [`Self::seed_place_for_a_new_shell`].
    pub(crate) fn place_for_a_new_tab_beside(&self) -> Option<profiles::SeedPlace> {
        self.place_for_a_new_tab_beside_through(&pane_folder::SystemProcessFolders)
    }

    /// [`Self::place_for_a_new_tab_beside`], its process read through `door`.
    pub(crate) fn place_for_a_new_tab_beside_through(
        &self,
        door: &dyn pane_folder::ProcessFolders,
    ) -> Option<profiles::SeedPlace> {
        match self.folder(door) {
            pane_folder::PaneFolder::Reported(folder)
            | pane_folder::PaneFolder::Process(folder) => {
                Some(profiles::SeedPlace::Carried(folder))
            }
            pane_folder::PaneFolder::Opened(_) | pane_folder::PaneFolder::Unknown(_) => None,
        }
    }

    /// [`Self::place_where_the_pane_stands`] with the kind a spawn weighs it by: **named** for a
    /// pane born in a named folder ([`Self::born_named`]), **carried** otherwise. Restart shell,
    /// Duplicate tab, Duplicate pane and the splits read this; `profiles::place_for` decides.
    pub(crate) fn seed_place_for_a_new_shell(&self) -> Option<profiles::SeedPlace> {
        self.seed_place_for_a_new_shell_through(&pane_folder::SystemProcessFolders)
    }

    /// [`Self::seed_place_for_a_new_shell`], its process read through `door`.
    pub(crate) fn seed_place_for_a_new_shell_through(
        &self,
        door: &dyn pane_folder::ProcessFolders,
    ) -> Option<profiles::SeedPlace> {
        self.place_where_the_pane_stands(door).map(|path| {
            if self.launch.born_named {
                profiles::SeedPlace::Named(path)
            } else {
                profiles::SeedPlace::Carried(path)
            }
        })
    }

    /// **Turn [`Self::has_rail`] on at the ledger's first mark**, and answer
    /// whether this call was the one that did — true at most once per leaf.
    ///
    /// Asked of the ledger and not of the bytes: a mark the ledger refused (an
    /// alternate-screen `OSC 133`, §3.2's isolated namespace) is a mark no rail
    /// will ever draw, so it reserves nothing either.
    pub(crate) fn hear_first_mark(&mut self) -> bool {
        if self.has_rail || self.session.command_marks().is_empty() {
            return false;
        }
        self.has_rail = true;
        true
    }

    /// The grid this pane is given for the rectangle `body` — the seat's pixels
    /// and whether this pane has a rail, through the one function that turns a
    /// seat into a grid ([`cmdrail::terminal_grid_for`]).
    ///
    /// **At this pane's own metrics** (ticket 37) — [`TermView::metrics`], derived from its rung —
    /// and never the window's: two panes of one window at two sizes are two grids for two equal
    /// rectangles.
    pub(crate) fn grid_for(&self, cell: &bt_render::CellMetrics, body: SeatViewport) -> GridSize {
        cmdrail::terminal_grid_for(cell, body, self.has_rail)
    }

    /// The title this pane's program **announced**, as opposed to one it merely
    /// repeated back.
    ///
    /// The name stack's second layer is "the program said what it is"
    /// ([`display_title`], mock-up 2593: "each is something someone actually
    /// said"). A program that sets the window title to *the path it was started
    /// from* has not said anything: it has read back its own command line, which
    /// this terminal wrote. Admitting it puts a fact the launcher already knows
    /// on top of the one layer that was going to carry a fact it does not — the
    /// folder the shell is standing in.
    ///
    /// It is not a hypothetical. `cmd.exe` calls `SetConsoleTitle` with its own
    /// image path on the way up, which ConPTY forwards as
    /// `ESC ]0;C:\WINDOWS\System32\cmd.exe BEL` — measured on this machine
    /// through a real pseudoconsole, not inferred. Every Command Prompt tab in
    /// this build is therefore *called* `C:\WINDOWS\System32\cmd.exe`, and would
    /// have gone on being called that after `OSC 7` gave it a real directory to
    /// be called instead, because a title outranks a folder.
    ///
    /// **The same rule the pane head already has, one layer lower.**
    /// [`pane_head_title`] drops a title equal to the profile's own *display
    /// name* on the grounds that it is "the shell agreeing with the launcher".
    /// A title that leads with the profile's own *program* is that same
    /// agreement said in the other vocabulary, and the reason it has to be
    /// caught here rather than there is that the tab's stack never had the check
    /// at all. Refusing it at the source gives both stacks the answer without
    /// either learning a second rule.
    ///
    /// **The prefix, not the whole string**, because Windows' console convention
    /// is `<image path> - <command line>` and `cmd.exe` uses it: at an idle
    /// prompt the title is its own path, and for as long as a command runs it is
    /// its own path, a dash, and the command. Both were measured off a real
    /// pseudoconsole here — `C:\WINDOWS\System32\cmd.exe` and
    /// `C:\WINDOWS\System32\cmd.exe - ping  -n 8 127.0.0.1`. Refusing only the
    /// exact match caught the first and let the second through, so a `cmd` tab
    /// went back to being called `C:\WINDOWS\System32\Syste…` for the whole of
    /// every command it ran.
    ///
    /// So the launcher's half is taken off and the **remainder is kept**, which
    /// is a gain rather than a concession: `ping -n 8 127.0.0.1` is the shell
    /// saying what it is doing, it is the one thing a `cmd` pane can say about
    /// being busy at all (it has no `OSC 133;C` to say it with — see
    /// [`profiles::Integration::CmdPrompt`]), and it is precisely the layer the
    /// name stack reserves for a program announcing itself. A remainder that is
    /// empty is no announcement, and the folder names the tab.
    ///
    /// The separator is required, so nothing a shell might mean is mistaken for
    /// this: `title Build` is kept whole, a program naming itself `cmd.exe`
    /// without its directory is kept, a title that merely *starts* with the path
    /// (`…\cmd.exe.log`) is kept, and a pane with no process behind it pays
    /// nothing. Compared without case because Windows paths are.
    pub(crate) fn announced_title(&self) -> Option<&str> {
        let title = self.session.window_title()?.trim();
        let Some(program) = &self.launch.program else {
            return Some(title);
        };
        let program = program.as_os_str().to_string_lossy();
        let Some(rest) = title
            .get(..program.len())
            .filter(|lead| lead.eq_ignore_ascii_case(&program))
            .and_then(|_| title.get(program.len()..))
        else {
            return Some(title);
        };
        // `<program>` alone, or `<program> - <what it is running>`.
        let announcement = match rest.strip_prefix(TITLE_ACTIVITY_SEPARATOR) {
            Some(activity) => activity.trim(),
            None if rest.is_empty() => "",
            // Something else entirely that happens to share a prefix.
            None => title,
        };
        (!announcement.is_empty()).then_some(announcement)
    }

    /// **Where this pane is standing**, for the layer of its name that answers
    /// that — §7.1.4's ladder, read through the one accessor that holds it:
    /// the last trusted `OSC 7` report, else where the shell was put down
    /// (`profiles::spawn_place`, with `HOME` already folded in).
    ///
    /// The name stack used to read `working_directory()`, which is the first
    /// rung alone, and the user's 2026-09-07 ruling names all of them: "from
    /// `OSC 7`, the integration's cwd report, or the profile's start folder
    /// before the first report". The difference is a whole prompt long and it is
    /// the one a reader sees first — a tab opened in `D:\Demo` was called
    /// `PowerShell 7` until the shell finished starting, then jumped. It is also
    /// the difference between a shell with integration and one without: a pane
    /// that never reports `OSC 7` at all had no folder layer under the old
    /// reading and now has the one the launcher gave it.
    ///
    /// One accessor and not a second ladder here, for
    /// [`bt_term::Session::reference_directory`]'s own reason: a pane cannot be
    /// standing in two places, and the ladder that answers `./a.md` is the
    /// ladder that answers "what is this tab called".
    pub(crate) fn standing_in(&self) -> Option<&Path> {
        self.session.reference_directory()
    }

    /// **The folder a door that opens a folder from this pane opens** (T-CWD-FROM-PROCESS): the
    /// shell's report, else its process's folder, else — with no process yet — where the pane
    /// was opened ([`pane_folder::pane_folder`]'s ladder). Read on the ask; the process is asked
    /// again only once the shell has written something since the last read, or its exit has been
    /// seen.
    pub(crate) fn folder(&self, door: &dyn pane_folder::ProcessFolders) -> pane_folder::PaneFolder {
        let shell = self.life.pty().and_then(|pty| {
            pty.shell_process_id()
                .map(|shell| pane_folder::ShellMoment {
                    shell,
                    output: pty.output_bytes_received(),
                    exited: self.life.exit_age().is_some(),
                })
        });
        pane_folder::pane_folder(&self.session, shell, &self.process_folder, door)
    }

    /// Everything the name stack reads off this shell, for deciding whether the
    /// chrome has to be relabelled.
    ///
    /// Both layers, because a tab's name is whichever of them answered — see
    /// [`resolve_title`]. Compared as a pair rather than watched separately so
    /// that a third layer added to that stack has one place to be added here.
    /// Owned rather than borrowed: it is sampled before the drain and compared
    /// after, and the drain is what may invalidate it.
    pub(crate) fn name_evidence(&self) -> (Option<String>, Option<PathBuf>) {
        (
            self.announced_title().map(str::to_owned),
            self.standing_in().map(Path::to_path_buf),
        )
    }

    /// The facts this one shell is reporting right now.
    ///
    /// On the leaf rather than on the tab, and that placement *is* half of
    /// D34/C36: **accounting is per leaf, aggregation is per tab**. Every field
    /// in [`SessionFacts`] is a fact about one shell — its status, and how far
    /// through its own revision counter the user has read — and two shells count
    /// their own. Asked of a tab through the deref, as it used to be, the answer
    /// was whichever pane happened to be holding the keyboard, reported as
    /// though it were the tab's.
    ///
    /// `tab_is_active` is passed in rather than read here because it is the one
    /// fact in the set that is not about this shell at all: it is about the tab
    /// holding it, and a leaf has no way to ask. `awaiting` too, for its own
    /// reason: the place in the queue is the ledger's, and the ledger is the
    /// child's record in the session registry (A4) — the pane asks it
    /// ([`TerminalPane::awaiting`]). See [`fleet_claim`] for the aggregation
    /// these feed.
    pub(crate) fn session_facts(&self, awaiting: bool, tab_is_active: bool) -> SessionFacts {
        SessionFacts {
            status: self.session.status(),
            output_revision: self.output_revision,
            last_seen_revision: self.last_seen_revision,
            tab_is_active,
            awaiting,
            turn: self.turn_account.agent_turn(),
        }
    }

    /// **What this one pane is running, for the one reader of running work** (0.4.10 plan row
    /// 87, part 87e): whether its shell is live ([`ShellLife::shell_is_live`]) and the two facts
    /// [`Self::session_facts`] hands the claim — the shell's command flag and the agent's turns —
    /// read by [`running_work::pane_work`]'s rule.
    pub(crate) fn pane_running_work(&self) -> running_work::RunningWork {
        running_work::pane_work(
            self.life.shell_is_live(),
            self.session.status().working,
            self.turn_account.agent_turn(),
        )
    }
}

impl ShellSession {
    /// Where bytes offered to this pane go — see [`PtyTarget`]. The façade's own: a target writes
    /// through `&self`, so it is spent here ([`Self::offer_input`]) and never handed out.
    fn input_target(&self) -> PtyTarget<'_> {
        PtyTarget::of(self.life.pty(), self.life.birth())
    }

    /// **Where the person's input to this pane goes** — keys, input-method commits, mouse
    /// reports, a pasted or dropped path: behind the paste this pane is owed while one is
    /// ([`Self::paste_hold`]), else where [`Self::input_target`] says. A program's own replies
    /// and the window's repairs are not the person's, and never wait behind a paste. Spent here
    /// ([`Self::write_person_input`]) and never handed out.
    fn person_input_target(&self) -> PtyTarget<'_> {
        match &self.paste_hold {
            Some(hold) => PtyTarget::BehindAPaste(hold),
            None => self.input_target(),
        }
    }

    /// Whether this pane is in birth for its shell and the shell has answered — the landing is
    /// due ([`runtime::panes::land_shell_birth`]).
    pub(crate) fn shell_answered(&self) -> bool {
        matches!(
            self.life.birth().map(|birth| &birth.waiting),
            Some(BirthWait::Shell(landing)) if landing.shell.answered()
        )
    }
}

impl ShellSession {
    /// **The session hears where the keyboard is, as a report** (the ownership contract's
    /// `report_keyboard_focus`, revision (c)1, ticket O-3).
    ///
    /// The window and the view compute the truth — window focus, the active tab, the focused
    /// seat ([`crate::runtime::terminal::seat_holds_the_keyboard`]) — and the session consumes it: bt-term keeps
    /// the DEC 1004 focus-reporting state and queues the `CSI I` / `CSI O` the child is owed.
    /// Asked once per drain, by [`Self::drain_shell_output`] alone, after the child's bytes are fed (they
    /// may be what switched the reports on) and before the replies are collected.
    pub(crate) fn report_keyboard_focus(&mut self, holds: bool) {
        self.session.set_keyboard_focus(holds);
    }
}

/// **The session's two owed-state doors** (the ownership contract's §2.1 and §2.2 invariant 5;
/// ticket O-5a, rulings E8 and E9, 2026-10-27): what a view has seen and what is owed to be
/// typed are written only here.
impl ShellSession {
    /// **A view reports the output revision it has seen** (§2.2 invariant 5, the owner's Q3
    /// ruling of 2026-10-11: unread is the session's, and every view reports what it painted).
    /// The session keeps the larger of what it holds and the report, so a stale report never
    /// brings an unread claim back for output already seen.
    pub(crate) fn mark_seen(&mut self, revision: u64) {
        self.last_seen_revision = self.last_seen_revision.max(revision);
    }

    /// **Queue a line to be typed at this shell's next prompt** (§7.54e ⑤), replacing any line
    /// still queued; [`Self::drain_shell_output`] spends it through [`Self::take_typing`].
    pub(crate) fn queue_typing(&mut self, text: String, submit: bool) {
        self.pending_typing = Some((text, submit));
    }

    /// **The line owed to this shell's prompt, taken** so one prompt receives it once.
    pub(crate) fn take_typing(&mut self) -> Option<(String, bool)> {
        self.pending_typing.take()
    }
}

/// **The one way a session's size changes after its birth** (the ownership contract's
/// `propose_size`, revision (b)1, ticket O-3), in its three stages.
///
/// A view, or the window acting for it, proposes; the session applies. Each stage applies
/// exactly what it names and nothing else, at the moment its caller always applied it — the
/// cell size when a pane's metrics are re-derived, the grid when its rectangle is solved, the
/// layout key when a window-wide fact the key carries moves — because merging them into one
/// proposal would reorder writes that happen at different moments. No other code calls the
/// session's cell-size setters, its `set_layout_key` or the local `resize_at` of a solve
/// (`every_sizing_write_is_a_size_proposal`); the session's own release of a resize
/// ([`Self::release_due_size`]) is the session's, not a proposal.
impl ShellSession {
    /// **The cell-size stage**: the session's cell height, width, ASCII baseline and face size
    /// for freshly derived metrics. Infallible, and applied even when the integer grid is
    /// unchanged: a larger face on the same grid is a new picture.
    pub(crate) fn propose_cell(&mut self, metrics: bt_render::CellMetrics) {
        self.session
            .set_cell_height_subpixels(metrics.cell_height_subpixels());
        self.session
            .set_cell_width_subpixels(cell_width_subpixels(metrics));
        self.session
            .set_ascii_baseline_subpixels(metrics.ascii_baseline_subpixels());
        self.session
            .set_font_size_subpixels(metrics.font_size_subpixels());
    }

    /// **The layout-key stage**: the key this session's math, tables and wrapping are laid out
    /// at. Infallible; `DualPlaneSession::set_layout_key` compares and invalidates only where
    /// the key differs.
    pub(crate) fn propose_layout(&mut self, key: bt_doc::LayoutKey) {
        self.session.set_layout_key(key);
    }

    /// **One pane hears one solved rectangle** — its own actor at once if it is on the glass, its
    /// child at the quiet boundary.
    ///
    /// The grid stage of the session's one sizing door, and the single road every geometry solve
    /// takes on its way to a leaf, focused or not. Splitting the timing in two is the whole point
    /// and is the user's 2026-08-06 ruling written down: the *picture* follows the hand in real
    /// time, so the actor reflows in this very turn, and the thing that is debounced is only the
    /// **notification to ConPTY** — a `ResizePseudoConsole` call that re-enters conhost, reflows
    /// the child's screen buffer and invalidates PSReadLine's anchor, which is not a thing to do
    /// sixty times a second on every pane of a split.
    ///
    /// Before this, only the pane holding the keyboard had a coalescer. Its siblings were told
    /// unconditionally on every `Resized`, so widening a window with four panes open made three
    /// unbounded ConPTY round trips per OS event on the window thread, and paid three PSReadLine
    /// anchor repairs per event on top. The pane with the keyboard is not the pane that can afford
    /// this; it is only the pane whose defect was noticed first.
    ///
    /// **And a pane behind another tab defers its own reflow too** (user report 2026-09-09). The
    /// walk that carries a solve to every tab is right and stays: the rectangle this window has is
    /// a fact about the window, and a tab that answered it only when somebody looked at it is a tab
    /// whose shell believes whatever was true last time it was on stage. What was wrong is the
    /// *timing* it borrowed. `resize_at` is a full vendor reflow of that pane's grid, on the window
    /// thread; six tabs made five of them per `Resized` and twelve made eleven, and measured on the
    /// reporter's machine that is what stopped the pane the hand was actually dragging from keeping
    /// up — the frame this window owes the glass was queued behind reflows of panes nobody could
    /// see. The ruling those reflows were paying is a ruling about the picture, and a hidden pane
    /// has none.
    ///
    /// So `Behind` schedules and does not reflow, and [`commit_leaf_resize`] does the reflow at the
    /// quiet boundary in the same breath as the ConPTY notification — the deferred-local-reflow
    /// path that release already documents and already runs whenever our own actor is behind the
    /// released rectangle. A hidden pane therefore still follows every resize; it arrives once per
    /// gesture rather than once per event, exactly like its child. [`Runtime::activate_tab`]
    /// re-solves and reflows the tab it puts on stage, so a tab brought forward mid-gesture is on
    /// the glass at the width it is being shown at.
    ///
    /// Answers whether our own grid moved, so a caller that keeps a shadow of it can follow.
    pub(crate) fn propose_size(&mut self, change: GridChange) -> Result<bool> {
        let GridChange {
            next: next_grid,
            physical,
            observed_at,
            on_stage,
            context,
            pane,
        } = change;
        let Some(reflow) = plan_grid_change(
            &mut self.pending_pty_resize,
            next_grid,
            self.conpty_grid,
            self.grid,
            physical,
            observed_at,
        ) else {
            return Ok(false);
        };
        // **`card pane resized`** (`BT_CARD_TRACE`, T-CARD-TRACE). A grid change is
        // not a view: it re-wraps the live screen and freezes whatever it pushes off
        // the top at the width it pushed it off at, so it is the one event that can
        // move a card's content out from under a number nobody touched. The line is
        // written here, above the `Behind` return, because a pane whose own reflow
        // is deferred has still been *given* the size — that is what the `commit=`
        // word is for. A plan that came back `None` changed nothing and writes
        // nothing, which is what keeps a divider drag from filling the file.
        let (stage, commit) = match on_stage {
            LeafOnStage::Shown => ("shown", "local"),
            LeafOnStage::Behind => ("behind", "queued"),
        };
        let before = (
            u32::from(self.grid.columns.get()),
            u32::from(self.grid.rows.get()),
        );
        let after = (
            u32::from(reflow.columns.get()),
            u32::from(reflow.rows.get()),
        );
        card_trace::line(|| {
            card_trace::PaneResized {
                pane,
                stage,
                commit,
                before,
                after,
            }
            .line()
        });
        if on_stage == LeafOnStage::Behind {
            return Ok(false);
        }
        self.session
            .resize_at(
                nonzero_u32(reflow.columns.get()),
                nonzero_u32(reflow.rows.get()),
                observed_at,
            )
            .context(context)?;
        self.grid = reflow;
        Ok(true)
    }

    /// Release whatever this one pane's quiet window has made due, and say when it could next be
    /// due.
    ///
    /// The counterpart of [`Self::propose_size`], and the only place `conpty_grid` moves: what the
    /// child was *told* is written exactly where it is told, so a drag that wanders out and comes
    /// back cancels its own request instead of replaying an intermediate size.
    pub(crate) fn release_due_size(
        &mut self,
        now: Instant,
        hand_on_the_geometry: bool,
    ) -> Result<(Option<LeafResizeCommit>, Option<Instant>)> {
        let (due, wake) =
            service_pending_pty_resize(&mut self.pending_pty_resize, now, hand_on_the_geometry);
        let Some(pending) = due else {
            return Ok((None, wake));
        };
        let local_grid = self.grid;
        let conpty_grid = self.conpty_grid;
        let integration = self.launch.integration;
        let commit = commit_leaf_resize(
            &mut self.session,
            self.life.pty_mut(),
            ResizeReanchor {
                pending: &mut self.pending_psreadline_resize_reanchor,
                integration,
            },
            ReleaseGrids {
                local: local_grid,
                conpty: conpty_grid,
                next: pending.grid,
            },
            pending.physical,
            now,
        )?;
        self.grid = pending.grid;
        self.conpty_grid = pending.grid;
        // **A shell still being born is owed this size when it lands** (T-BIRTH-OFF-WINDOW,
        // T-FALLBACK-OWED-RESIZE): it was asked for at the grid of its request, and nothing above
        // could tell it. A pane's first birth and a birth-death fallback carry the same landing fact.
        if commit.told_the_child {
            self.life.owe_landing_size(pending.physical);
        }
        Ok((Some(commit), wake))
    }
}

/// **The façade's writes on its terminal** (A15): every change a caller outside asks of the
/// session's [`DualPlaneSession`], by name. Each says what it does and does nothing else; a
/// helper that needs the model lent is called from here, so the façade is the one that lends it.
impl ShellSession {
    /// The person has looked: the terminal's attention latch is spent.
    pub(crate) fn model_clear_attention(&mut self) {
        self.session.clear_attention();
    }

    /// The decoration-state trace (`BT_DECOR_TRACE`), written when a frame is asked for.
    pub(crate) fn model_trace_decorations(&mut self) {
        self.session.trace_decorations();
    }

    /// [`TermViewPorts::port_set_selection`].
    pub(crate) fn model_port_set_selection(&mut self, selection: Option<ViewSelection>) {
        self.session.port_set_selection(selection);
    }

    /// [`TermViewPorts::port_clear_selection`].
    pub(crate) fn model_port_clear_selection(&mut self) {
        self.session.port_clear_selection();
    }

    /// [`TermViewPorts::port_math_hover`].
    pub(crate) fn model_port_math_hover(&mut self, anchor: Option<&MathBlockAnchor>) -> bool {
        self.session.port_math_hover(anchor)
    }

    /// [`TermViewPorts::port_math_toggle_presentation`].
    pub(crate) fn model_port_math_toggle_presentation(
        &mut self,
        presentation: Option<bt_term::MathTogglePresentation>,
    ) {
        self.session.port_math_toggle_presentation(presentation);
    }

    /// [`TermViewPorts::port_toggle_math_source`].
    pub(crate) fn model_port_toggle_math_source(&mut self, anchor: &MathBlockAnchor) -> bool {
        self.session.port_toggle_math_source(anchor)
    }

    /// [`TermViewPorts::port_scroll_math_block`].
    pub(crate) fn model_port_scroll_math_block(
        &mut self,
        anchor: &MathBlockAnchor,
        horizontal: i32,
        vertical: i32,
    ) -> bool {
        self.session
            .port_scroll_math_block(anchor, horizontal, vertical)
    }

    /// [`TermViewPorts::port_release_presentation_hold`].
    pub(crate) fn model_port_release_presentation_hold(&mut self) -> bool {
        self.session.port_release_presentation_hold()
    }

    /// The copied selection taken down, with the view's projection of it, when it is still the
    /// text that was copied ([`runtime::clear_copied_selection`]).
    pub(crate) fn drop_copied_selection(
        &mut self,
        projection: &mut ViewportProjection,
        copied: &str,
    ) -> bool {
        runtime::clear_copied_selection(&mut self.session, projection, copied)
    }

    /// Display formulas drawn as bands, or not.
    pub(crate) fn model_set_display_math_bands(&mut self, enabled: bool) -> bool {
        self.session.set_display_math_bands(enabled)
    }

    /// Inline formulas drawn as bands, or not.
    pub(crate) fn model_set_inline_math_bands(&mut self, enabled: bool) -> bool {
        self.session.set_inline_math_bands(enabled)
    }

    /// The formulas' layout options.
    pub(crate) fn model_set_math_layout_options(&mut self, options: MathLayoutOptions) {
        self.session.set_math_layout_options(options);
    }

    /// Tables drawn as bands, or not.
    pub(crate) fn model_set_table_bands(&mut self, enabled: bool) -> bool {
        self.session.set_table_bands(enabled)
    }

    /// The decoration work in flight forgotten, its answers refused when they come.
    pub(crate) fn model_forget_work_in_flight(&mut self) {
        self.session.forget_work_in_flight();
    }

    /// The scrollback's frozen quota.
    pub(crate) fn model_set_frozen_quota(&mut self, quota: NonZeroUsize) {
        self.session.set_frozen_quota(quota);
    }

    /// A dead program's modes reset without a byte to the child.
    pub(crate) fn model_reset_program_modes(
        &mut self,
        transport: bt_term::PtyTransport,
    ) -> std::result::Result<(), bt_term::SessionError> {
        self.session.reset_program_modes(transport)
    }

    /// The start of one drain turn's feeds ([`DualPlaneSession::begin_feed_turn`]).
    pub(crate) fn model_begin_feed_turn(&mut self) {
        self.session.begin_feed_turn();
    }

    /// The end of one drain turn's feeds.
    pub(crate) fn model_end_feed_turn(&mut self) {
        self.session.end_feed_turn();
    }

    /// Ask the worker about a link's target.
    pub(crate) fn model_ask_about_link_target(&mut self, path: PathBuf) {
        self.session.ask_about_link_target(path);
    }

    /// Ask the worker about a link's target again.
    pub(crate) fn model_re_ask_about_link_target(&mut self, path: PathBuf) {
        self.session.re_ask_about_link_target(path);
    }

    /// The person typed into this pane.
    pub(crate) fn model_note_user_input(&mut self) {
        self.session.note_user_input();
    }

    /// A DEC 2026 synchronized update past its deadline, finished.
    pub(crate) fn model_finish_synchronized_update(
        &mut self,
        now: Instant,
    ) -> std::result::Result<bool, bt_term::SessionError> {
        self.session.finish_synchronized_update(now)
    }

    /// The screen cleared, keeping the cursor's row.
    pub(crate) fn model_clear_screen_keeping_cursor_row(
        &mut self,
        host: bt_term::HostScreen,
    ) -> std::result::Result<(), bt_term::SessionError> {
        self.session.clear_screen_keeping_cursor_row(host)
    }

    /// Bytes fed to the terminal model as if the child had said them: a banner, a kept face, the
    /// transcript's erase. The child is told nothing.
    pub(crate) fn feed_locally(
        &mut self,
        bytes: &[u8],
    ) -> std::result::Result<(), bt_term::SessionError> {
        self.session.feed(bytes)
    }

    /// A formula's answer from the worker.
    pub(crate) fn model_complete_worker_result(
        &mut self,
        task: bt_detect::DetectionTask,
        result: std::result::Result<MathRaster, MathRenderError>,
    ) -> bool {
        self.session.complete_worker_result(task, result)
    }

    /// A live formula's answer from the worker.
    pub(crate) fn model_complete_live_worker_result(
        &mut self,
        task: bt_detect::LiveDetectionTask,
        result: std::result::Result<MathRaster, MathRenderError>,
    ) -> bool {
        self.session.complete_live_worker_result(task, result)
    }

    /// An inline image's decode.
    pub(crate) fn model_complete_inline_image_result(
        &mut self,
        task: bt_term::InlineImageTask,
        result: std::result::Result<bt_term::DecodedInlineImage, bt_term::InlineImageDecodeError>,
    ) -> bool {
        self.session.complete_inline_image_result(task, result)
    }

    /// An inline image's scaling.
    pub(crate) fn model_complete_inline_image_scale(
        &mut self,
        scaled: bt_term::ScaledInlineImage,
    ) -> bool {
        self.session.complete_inline_image_scale(scaled)
    }

    /// A path's verdict.
    pub(crate) fn model_complete_path_verification(
        &mut self,
        path: PathBuf,
        verdict: bt_term::PathVerdict,
    ) -> bool {
        self.session.complete_path_verification(path, verdict)
    }

    /// A failed decoration task held until new input could change its answer.
    pub(crate) fn model_hold_decoration_task_until_new_input(
        &mut self,
        task: SessionDecorationTask,
    ) {
        self.session.hold_decoration_task_until_new_input(task);
    }

    /// The pane's queued decoration work handed to the computation lane
    /// ([`runtime::dispatch_pending_math_tasks`]); whether the lane was turned off.
    pub(crate) fn hand_out_decoration_work(
        &mut self,
        address: ShellAddress,
        lane: &computation_lane::ComputationLane,
        running: &mut bool,
        notice_pending: &mut bool,
    ) -> bool {
        runtime::dispatch_pending_math_tasks(
            address,
            &mut self.session,
            lane,
            running,
            notice_pending,
        )
    }

    /// The pane's grid projected into its view's frame ([`bt_compose::project`]), which files
    /// the paths it drew as the session's questions.
    pub(crate) fn project_frame(
        &mut self,
        view: &mut ViewportProjection,
    ) -> std::result::Result<bt_compose::Projected, bt_viewport::FrameProjectionError> {
        bt_compose::project(bt_compose::Pane {
            session: &mut self.session,
            view,
        })
    }

    /// The detection pass over a projected frame ([`bt_compose::schedule`]).
    pub(crate) fn schedule_frame(&mut self, frame: &bt_viewport::ViewportFrame) -> usize {
        bt_compose::schedule(&mut self.session, frame)
    }

    /// A published frame acknowledged ([`bt_compose::acknowledge`]).
    pub(crate) fn acknowledge(&mut self, frame: &bt_viewport::ViewportFrame, at: Instant) {
        bt_compose::acknowledge(&mut self.session, frame, at);
    }

    /// The live formulas' stability advanced ([`bt_compose::advance_live_stability`]).
    pub(crate) fn model_advance_live_stability(&mut self, now: Instant) -> bool {
        bt_compose::advance_live_stability(&mut self.session, now)
    }
}

/// **The façade's births** (A15: lifecycle, create): a pane put down, waiting for its shell, and
/// the half of its birth that needs the shell — every write of a birth to the session made here,
/// the view's projection left to the window's caller.
impl ShellSession {
    /// **A pane waits for the shell asked for it**: put down where the decision says it will stand —
    /// so a pane split off or restarted from it while it is being born starts there — and in birth on
    /// `shell`, at the grid the shell is being born at, until [`runtime::panes::land_shell_birth`].
    pub(crate) fn await_shell(
        &mut self,
        shell: pty_door::ShellBirth,
        decision: BirthDecision,
        seed: &LeafSeed,
    ) {
        let spawn_profile = decision.spawn_profile.clone();
        self.place_born_shell(&decision, &spawn_profile, false);
        self.life.begin_birth(PaneBirth {
            seed: seed.clone(),
            probe_input: None,
            typed: std::cell::RefCell::default(),
            waiting: BirthWait::Shell(ShellLanding {
                shell,
                decision,
                born_grid: self.grid,
                owed_physical: None,
            }),
        });
    }

    /// **The half of a pane's birth that needs its shell** — run at creation for a pane with no shell
    /// to wait for, and at the landing for one whose shell was asked of `bt-pty-birth`
    /// (`land_shell_birth`): the same code on both roads, so a pane that waited for its shell is the
    /// pane that would have been made had the shell been there at once.
    ///
    /// `pty` is the shell that was born (`None`: no program, the probe's direct input, a pane waiting
    /// on a row, or a birth that failed). `in_birth` is a pane still waiting on a row, about which
    /// nothing is said yet. The view's projection is the caller's ([`finish_leaf_birth`]), made from
    /// the terminal this leaves.
    pub(crate) fn finish_birth(
        &mut self,
        pty: Option<PtySession>,
        decision: &BirthDecision,
        seed: &LeafSeed,
        probe_input: Option<&[u8]>,
        in_birth: bool,
    ) -> Result<()> {
        let mut pty = pty;
        let shell_fallback = pty.as_mut().and_then(PtySession::take_shell_fallback);
        self.life.record_spawn_fallback(shell_fallback.clone());
        // **A stand-in is no resume** (row 195, review N2): when the vendor's program resolved but would
        // not start, `bt-pty`'s last resort is what runs, and it is no agent this pane can account for
        // — the record goes, and the pane says which session did not come back. The registry was told
        // so when the child was committed (`ChildLanding::StoodIn`); what is said here is the pane's.
        // A resume is what the birth reserved its child as ([`create_leaf_session`]).
        let resumed = pty.is_some() && resuming_vendor(seed, &decision.started).is_some();
        let stood_in = shell_fallback.is_some() && resumed;
        if stood_in {
            // Nor are its turns an agent's (row 75): the stand-in is read by the shell's rule.
            self.turn_account = agent_turns::TurnAccount::default();
        }
        // A resume this birth started: not one stood in for, nor one whose folder was gone (no shell).
        let resume_runs = resumed && !stood_in;
        // **A pane born on the inbox ConPTY says so, once, and why** (T-KEYBOARD-RECORDS). The
        // process falls back to Windows' own ConPTY when the packaged pair is missing or will not
        // load; that pane gets no win32-input-mode key records (`input::key_records`), so a line in
        // `diagnostics.log` is what tells a reader why Ctrl+Enter reaches its console program as Enter.
        if let Some(reason) = pty.as_ref().and_then(PtySession::inbox_conpty_reason) {
            diagnostics::note(&format!(
                "ConPTY: this pane runs on the Windows inbox ConPTY ({reason}); no key records are \
                 written to it"
            ));
        }
        let mut resolved_program = decision.program.clone();
        let mut resolved_shell = decision.program_kind.clone();
        // **A pane is the shell it is actually running.** When the profile's own
        // program would not start, `bt-pty` falls back once to `powershell.exe` and
        // hands back the notice that says so — so what this leaf *is*, from here on,
        // is the default profile. Leaving `seed.profile` in place would put a Git
        // mark over a PowerShell, name the pane "Git Bash", and write `"gitbash"`
        // into the session file for a shell that was never bash; the tab would go on
        // claiming it forever, across restarts, with no way to notice.
        //
        // This is `M2-restart-shell-contract.md` §3/§5#3's rule — "unknown or
        // missing shell → fall to the default profile, and never silently" — as far
        // as this ticket can carry it. The *silently* half is already answered by the
        // notice, which `Runtime::redraw` surfaces; turning that one-line notice into
        // the contract's first-line banner is the later ticket's, and it upgrades the
        // channel rather than this decision.
        //
        // For the default profile itself this changes nothing, because that fallback
        // is `pwsh` → `powershell.exe` *within* the same profile: `fallback_profile()`
        // is what it already was.
        let profile = if let Some(fallback) = &shell_fallback {
            // And it is no longer running the program it was asked for either: the
            // one fact that field exists to answer is "what is behind this pane", so
            // it follows the swap the same way the profile does.
            resolved_program = Some(PathBuf::from(fallback.started));
            // `bt-pty`'s last resort is Windows PowerShell, which is no WSL launcher and no Cygwin
            // program.
            resolved_shell = profiles::ShellProgram::Native;
            profiles::fallback_profile_id().to_owned()
        } else {
            // **The profile that was started, not the one that was asked for**
            // (review row R4-1). The same sentence the arm above it writes for
            // `bt-pty`'s own swap, reached one step earlier: a pane whose saved
            // profile has no program on this machine came up as the default, and a
            // leaf still claiming to be Git Bash would write `"gitbash"` back into
            // `session.json` for a shell that is not one — so the next launch would
            // meet the same missing program and say the same thing again, for ever.
            decision.spawn_profile.clone()
        };
        // Before the place: the namespace `place_leaf` tells the session is read off it.
        self.launch.program_kind = resolved_shell;
        let session = &mut self.session;
        // **The other way into the same degradation**, and the half that used to be
        // silent. A saved leaf naming a profile this build does not have resolves to
        // `fallback_profile()` before the spawn, so the shell starts cleanly and
        // `bt-pty` has nothing to report — the pane simply came up a PowerShell,
        // having been something else when it was saved, with nothing said. §3 and
        // §5#3 give both ways in one rule, so they get one line in one register.
        if let Some(unknown) = seed.unknown_profile_id.as_ref().filter(|_| !in_birth) {
            session
                .feed(unknown_profile_banner(unknown).as_bytes())
                .context("write the unknown-profile banner into the leaf's first line")?;
        }
        // **And the third way in, which used to be a panic** (review row R4-1). A
        // profile this build knows perfectly well, whose program is not on this
        // machine any more. It gets the same register as the two around it — the
        // profile that was asked for, the one standing in for it, one line, dim —
        // because from the reader's side it is the same event: the pane is back, and
        // it is not the shell they left in it.
        match &decision.started {
            // Nothing has been decided about a pane in birth, so there is nothing to say yet.
            _ if in_birth => {}
            Started::AsAsked => {}
            Started::FellBack(to) => {
                session
                    .feed(missing_program_banner(&seed.profile, to).as_bytes())
                    .context("write the missing-program banner into the leaf's first line")?;
            }
            // Nothing on this machine can stand in, so there is no shell behind this
            // pane at all: no shell was asked for and what is left is a pane that
            // holds its place in the tree and says why it is empty.
            Started::Nothing => {
                session
                    .feed(no_program_banner(&seed.profile).as_bytes())
                    .context("write the no-program banner into the leaf's first line")?;
            }
        }
        if let Some(fallback) = &shell_fallback {
            session
                // `seed.profile`, not `profile`: the banner's subject is the profile
                // the user asked for, which is exactly the one the line above has
                // just stopped this leaf from claiming to be.
                .feed(fallback_banner(fallback, &seed.profile).as_bytes())
                .context("write the shell fallback banner into the leaf's first line")?;
        }
        // **And a session that did not come back** (row 195): a shell handed back after its resumed
        // agent exited before a hook spoke, or a resume whose program this machine could not start.
        if let Some(line) =
            could_not_resume_line(seed, &decision.started, stood_in).filter(|_| !in_birth)
        {
            session
                .feed(banner_line(&line).as_bytes())
                .context("write the could-not-resume line into the leaf's first line")?;
        }
        // **And a resume whose launch did not all come back** (row 74): the flags it came back without.
        if let Some(line) = resumed_without_line(seed, decision, resume_runs).filter(|_| !in_birth)
        {
            session
                .feed(banner_line(&line).as_bytes())
                .context("write the resumed-without line into the leaf's first line")?;
        }
        if let Some(bytes) = probe_input.filter(|_| !in_birth) {
            session
                .feed(bytes)
                .context("feed BT_PROBE_INPUT bytes directly into terminal")?;
        }
        self.place_born_shell(decision, &profile, in_birth);
        // Which modes the carrier itself keeps on, for the two roads that reset a dead program's
        // modes without a byte to the child: the person's verb and the session's own return from a
        // stranded alternate screen. The pane's pseudoconsole is fixed here, at its birth.
        self.session.set_pty_transport(
            match pty.as_ref().map_or(
                bt_pty::ConPtyKind::NotConPty,
                bt_pty::PtySession::conpty_kind,
            ) {
                bt_pty::ConPtyKind::Shipped | bt_pty::ConPtyKind::Inbox => {
                    bt_term::PtyTransport::ConPty
                }
                bt_pty::ConPtyKind::NotConPty => bt_term::PtyTransport::Unix,
            },
        );
        // A wake-up is the other end of a reader thread, and there is no thread
        // when there is no ConPTY — see the field.
        if pty.is_none() {
            self.wake = None;
        }
        self.launch.paste_recipient = profiles::paste_recipient(
            profiles::index_of_id(&profile),
            &self.launch.program_kind,
            &bt_pty::SystemShellEnvironment,
        );
        // The door of the profile this pane actually came up as, read once,
        // here, where that profile is finally known — after both fallbacks. See
        // the field for why it is not read again later.
        self.launch.integration = profiles::row_of(&profile)
            .map_or(profiles::Integration::None, |row| {
                profiles::door_of(&row, &self.launch.program_kind)
            });
        self.launch.profile = profile;
        self.launch.program = resolved_program;
        self.life.land(pty);
        Ok(())
    }

    /// **Where a pane stands, said for the profile it is (or will be) running** — the spawn's place
    /// crossed into `profile`'s namespace after a fallback (`birth_place_of_the_started_shell`), told
    /// to the session as the second rung of §7.1.4's ladder, and kept on the leaf. A pane still waiting
    /// on a row was never put down anywhere; its seed says where it will be.
    pub(crate) fn place_born_shell(
        &mut self,
        decision: &BirthDecision,
        profile: &str,
        in_birth: bool,
    ) {
        // **And the place it was born in is said in the namespace of the shell that started**
        // (T-RESTART-CWD round 2): `spawn_place` was resolved for `spawn_profile`, and after the swap
        // this leaf is `profile`.
        let (spawn_place, at_shell_home) = birth_place_of_the_started_shell(
            &decision.spawn_profile,
            profile,
            decision.spawn_place.clone(),
            decision.at_shell_home,
        );
        // The second rung of §7.1.4's ladder, told to the shell that is standing on it. Only the spawn
        // knows it (`profiles::spawn_place` has already folded HOME into it), so pushing it here is
        // what keeps relative text in this pane from being measured by a second copy of the ladder.
        self.session.set_spawn_directory(spawn_place.clone());
        // And whether that rung is a *mark* rather than a place: a WSL leaf opening at its own `$HOME`
        // was handed `--cd ~`, which only the shell can expand, so the session reads the expansion off
        // the pane's first `OSC 7` report (§7.30, 2026-09-07).
        self.session.set_spawn_at_shell_home(at_shell_home);
        // T-3, and it arrives beside the rung above for the same reason: which spelling of an absolute
        // path this pane's shell prints is a fact about the shell that started — the program it ran
        // (`leaf.program_kind`) and the row it was started for (`profile`, after any fallback). A Git Bash
        // prints `/d/Demo/report.md` and a WSL bash prints `/mnt/d/Demo/report.md` for files that are
        // really on this disk.
        self.session
            .set_path_namespace(profiles::printed_path_namespace(
                profiles::index_of_id(profile),
                &self.launch.program_kind,
                &bt_pty::SystemShellEnvironment,
            ));
        // Named only while the started shell stands in the named folder: a fallback profile that
        // could not spell it was put down elsewhere (`birth_place_of_the_started_shell`).
        self.launch.born_named = !in_birth && decision.named && spawn_place.is_some();
        // A pane in birth was never put down anywhere yet; its seed still says where it will be.
        self.launch.spawn_place = spawn_place.filter(|_| !in_birth);
    }
}

/// **The façade's lifecycle** (A15): the shell's life moves only here, along the edges
/// [`ShellLife`]'s transitions name, and a shell leaves the session only through the retirement
/// door (`bt_pty::retire_session`, SD D-81). The roads that decide when — the birth's landing,
/// the reaper, the roads that end a pane — are the window's, and call these.
impl ShellSession {
    /// **Shellless or Released → InBirth** ([`ShellLife::begin_birth`]).
    pub(crate) fn begin_shell_birth(&mut self, birth: PaneBirth) {
        self.life.begin_birth(birth);
    }

    /// **InBirth → Shellless**: the birth leaves the session, to be landed
    /// ([`ShellLife::take_birth`]).
    pub(crate) fn take_shell_birth(&mut self) -> Option<PaneBirth> {
        self.life.take_birth()
    }

    /// The spawn-time fallback record, taken by the road that says it or drops it.
    pub(crate) fn take_shell_spawn_fallback(&mut self) -> Option<bt_pty::ShellFallback> {
        self.life.take_spawn_fallback()
    }

    /// **Shellless or Released → FallingBack** ([`ShellLife::fall_back`]).
    pub(crate) fn shell_falls_back(&mut self, fallback: BirthDeathFallback) {
        self.life.fall_back(fallback);
    }

    /// **FallingBack → Released** ([`ShellLife::take_fallback`]).
    pub(crate) fn take_birth_death_fallback(&mut self) -> Option<BirthDeathFallback> {
        self.life.take_fallback()
    }

    /// **The exit probe** (exit detection): the shell's `PtySession::try_wait`, the one probe there
    /// is, asked once. [`ExitProbe::NoShell`] for a session holding no pseudoconsole.
    pub(crate) fn probe_exit(&mut self) -> std::result::Result<ExitProbe, bt_pty::PtyError> {
        let Some(pty) = self.life.pty_mut() else {
            return Ok(ExitProbe::NoShell);
        };
        Ok(match pty.try_wait()? {
            None => ExitProbe::Running,
            Some(status) => ExitProbe::Exited {
                code: status.signal().is_none().then(|| status.exit_code()),
            },
        })
    }

    /// The exited shell's retained birth fallback, taken for the last resort.
    pub(crate) fn take_pty_birth_fallback(&mut self) -> Option<bt_pty::BirthFallback> {
        self.life
            .pty_mut()
            .and_then(PtySession::take_birth_fallback)
    }

    /// **Live → ExitDraining** ([`ShellLife::exit_draining`]).
    pub(crate) fn shell_exit_draining(&mut self, exit_age: Duration) {
        self.life.exit_draining(exit_age);
    }

    /// **→ Exited** ([`ShellLife::exited`]); whether the exit is new.
    pub(crate) fn shell_exited(&mut self, exit_age: Duration) -> bool {
        self.life.exited(exit_age)
    }

    /// **A dead shell released and retired** ([`ShellLife::release_dead_shell`]), through the
    /// retirement door.
    pub(crate) fn retire_dead_shell(&mut self) {
        if let Some(old) = self.life.release_dead_shell() {
            bt_pty::retire_session(old);
        }
    }

    /// **Live, ExitDraining or Exited → Released** ([`ShellLife::retire`]): a road that ends the
    /// pane retires its shell, through the retirement door.
    pub(crate) fn retire_shell(&mut self) {
        if let Some(pty) = self.life.retire() {
            bt_pty::retire_session(pty);
        }
    }

    /// **A kept death's face**: the one line both kept deaths append, after the shell's own
    /// output when it wrote any; the wake let go (no reader thread is left) and the life moved to
    /// Kept.
    pub(crate) fn keep_with_face(&mut self, said: &str, had_output: bool) -> Result<()> {
        let face = banner_line(said);
        let face = if had_output {
            format!("\r\n{face}")
        } else {
            face
        };
        self.session
            .feed(face.as_bytes())
            .context("append the kept death's face to its pane")?;
        self.wake = None;
        self.life.keep_birth_death();
        Ok(())
    }

    /// **The resize owed since the birth was asked for, told to the shell that has just landed**
    /// (an ordinary pane birth and a birth-death fallback spend [`ShellLanding::owed_physical`]
    /// here), through the same admitted PTY-resize door every released resize takes
    /// (`doors::PtyResize`, row 12).
    pub(crate) fn apply_owed_resize(
        &mut self,
        born_grid: GridSize,
        owed_physical: Option<PhysicalSize<u32>>,
    ) -> Result<()> {
        let grid = self.conpty_grid;
        if let (Some(pty), Some(physical)) = (self.life.pty_mut(), owed_physical)
            && grid != born_grid
        {
            bt_platform::admission::admitted::<doors::PtyResize, _>(|token| {
                pty_door::resize(token, pty, pty_size(grid, physical)).map_err(anyhow::Error::from)
            })
            .unwrap_or_else(|refused| Err(anyhow::Error::from(refused)))
            .context("tell a landed shell the grid its pane moved to while it was being born")?;
        }
        Ok(())
    }
}

/// **What the exit probe found** ([`ShellSession::probe_exit`]): no pseudoconsole to ask, a shell
/// still running, or one that exited — with its code, or none when a signal ended it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ExitProbe {
    NoShell,
    Running,
    Exited { code: Option<u32> },
}

/// **The façade's own small facts** (A15): the bell's edge, the end of the pane's place, the
/// agent's turns, the registry's marks, the paste the card asks about and the input held behind
/// a paste — each written here and nowhere else.
impl ShellSession {
    /// The bell the pane has latched, announced or not.
    pub(crate) fn set_bell_reported(&mut self, reported: bool) {
        self.attention.bell_reported = reported;
    }

    /// A road that ends this pane has given its place up.
    pub(crate) fn note_attention_ended(&mut self) {
        self.attention_ended = true;
    }

    /// **A resume's turns are its agent's from birth** (row 75), or the shell's.
    pub(crate) fn bear_turns(&mut self, resumed: bool) {
        self.turn_account = agent_turns::TurnAccount::born_beside(resumed);
    }

    /// **A turn arrival from this pane's hook**, read against the program the registry says the
    /// pane runs ([`agent_resume::child_as_registered`]) and this shell's output so far.
    pub(crate) fn hear_agent_turn_step(
        &mut self,
        step: attention_map::TurnStep,
        family: &str,
        program: &bt_workbench::session::ChildProgram,
    ) {
        let child = agent_resume::child_as_registered(program, self.session.command_marks());
        self.turn_account
            .hear_turn_step(step, family, child, self.output_revision);
    }

    /// **A typed agent's turns end with its command** (0.4.10 plan row 75).
    pub(crate) fn settle_agent_turn_command(&mut self) {
        self.turn_account
            .settle_turn_command(self.session.command_marks());
    }

    /// **The command-marks revision the registry has been told**, recorded; whether it moved
    /// since it was last told ([`runtime::terminal::tell_the_registry`]).
    pub(crate) fn marks_moved(&mut self) -> Option<u64> {
        let revision = self.session.command_marks_revision();
        (revision != self.marks_told).then(|| {
            self.marks_told = revision;
            revision
        })
    }

    /// **The multi-line paste the card asks about**, staged on this pane, or none.
    pub(crate) fn stage_pending_paste(&mut self, pending: Option<PendingPaste>) {
        self.pending_paste = pending;
    }

    /// The paste the card asked about, taken by its answer so it is spent once.
    pub(crate) fn take_staged_paste(&mut self) -> Option<PendingPaste> {
        self.pending_paste.take()
    }

    /// A key on the card, spent on the pending paste ([`runtime::paste_card_step`]):
    /// `None` when this pane holds none, else the answer the key gave, if it gave one.
    pub(crate) fn step_pending_paste(&mut self, key: PasteCardKey) -> Option<Option<PasteAnswer>> {
        self.pending_paste
            .as_mut()
            .map(|pending| runtime::paste_card_step(pending, key))
    }

    /// A paste queued behind this pane's hold, the hold made if there was none.
    pub(crate) fn hold_paste(&mut self, id: clipboard_lane::ClipboardId) {
        self.paste_hold
            .get_or_insert_with(clipboard_lane::PasteHold::default)
            .queue_paste(id);
    }

    /// The hold, taken off the pane while its front is spent.
    pub(crate) fn take_paste_hold(&mut self) -> Option<clipboard_lane::PasteHold> {
        self.paste_hold.take()
    }

    /// The hold, put back on the pane.
    pub(crate) fn restore_paste_hold(&mut self, hold: clipboard_lane::PasteHold) {
        self.paste_hold = Some(hold);
    }
}

/// **The façade's quiet end of a resize** (A15, the one ordered resize): the transaction the
/// session's own release opened ([`Self::release_due_size`]) settles here once its child has been
/// quiet, and the PowerShell prompt's re-anchoring chord it owes is taken here, once.
impl ShellSession {
    /// The resize transaction finished if it has been quiet long enough; whether it was.
    pub(crate) fn model_finish_resize_if_quiescent(
        &mut self,
        now: Instant,
    ) -> std::result::Result<bool, bt_term::SessionError> {
        self.session.finish_resize_if_quiescent(now)
    }

    /// **The re-anchoring chord a released resize owes the prompt**, taken once
    /// ([`runtime::take_psreadline_resize_reanchor_input`]), read against the integration
    /// this shell was started behind and whether its prompt opened in order.
    pub(crate) fn take_resize_reanchor_input(&mut self) -> Option<&'static [u8]> {
        let prompt_the_shell_opened = self.session.shell_prompt_opened_in_order();
        runtime::take_psreadline_resize_reanchor_input(
            ResizeReanchor {
                pending: &mut self.pending_psreadline_resize_reanchor,
                integration: self.launch.integration,
            },
            prompt_the_shell_opened,
        )
    }
}

/// **The façade's foreground-program reading** (T-PANE-COLUMNS E8; A15): the cadence of the
/// worker's reads and the compact fact they leave in the terminal are the session's, written only
/// here — the request booked, the answer landed in the shell that asked and in no other.
impl ShellSession {
    /// **Whether the worker is to be asked about this shell now**, by its cadence: at once after an
    /// OSC 133 command start (the terminal's probe request, spent here), and every
    /// [`foreground_program::OBSERVATION_INTERVAL`] while the pane's last capture held a frame
    /// candidate. A `true` books the request in the cadence; [`foreground_program::request`] sends
    /// it.
    pub(crate) fn foreground_request_due(&mut self, now: Instant) -> bool {
        let command_started = self.session.take_foreground_program_probe_request();
        let candidate = self.session.foreground_program_probe_is_armed();
        self.foreground_program_cadence
            .should_request(now, command_started, candidate)
    }

    /// The shell process a foreground request asks about, while this session holds one.
    pub(crate) fn pty_shell_process_id(&self) -> Option<bt_pty::ShellProcessId> {
        self.life
            .pty()
            .and_then(bt_pty::PtySession::shell_process_id)
    }

    /// **A booked request that could not be sent** (no shell process, or the worker gone): nothing
    /// can arrive for it, so the cadence is not left permanently in flight.
    pub(crate) fn foreground_request_lost(&mut self) {
        let _ = self.foreground_program_cadence.answered();
    }

    /// Land one answer only in the shell that asked: `shown` is the child the pane shows now,
    /// `asked` the one the request named. `None` is a stale answer; `Some` says whether the
    /// compact session-owned fact changed and whether one command-start request was coalesced
    /// behind this answer.
    pub(crate) fn apply_foreground_answer(
        &mut self,
        shown: ChildKey,
        asked: ChildKey,
        program: bt_platform::foreground_program::ForegroundProgram,
    ) -> Option<(bool, bool)> {
        if shown != asked {
            return None;
        }
        let follow_up = self.foreground_program_cadence.answered();
        let program = match program {
            bt_platform::foreground_program::ForegroundProgram::Known(image) => {
                bt_detect::ForegroundProgram::known(image)
            }
            bt_platform::foreground_program::ForegroundProgram::Unknown => {
                bt_detect::ForegroundProgram::Unknown
            }
        };
        let changed = self.session.foreground_program() != &program;
        self.session.apply_foreground_program(program);
        Some((changed, follow_up))
    }
}

/// **The façade's drain** (A15, transport): the one place a shell is heard to speak — its bytes
/// fed, its replies returned, its marks and its owed prompt line read.
impl ShellSession {
    /// Drain one shell's pipe into its own screen.
    ///
    /// "Name" and not "title", and the difference was a live bug. This used to watch
    /// `window_title` alone, which is one of the two things [`crate::resolve_title`] reads
    /// off a shell; the other is the folder it reported over OSC 7, and that is the
    /// layer that names most tabs most of the time. A `cd` therefore moved a tab's
    /// name without marking the chrome for redrawing, and the strip went on showing
    /// the previous folder until some unrelated event — a click, a resize, a tab
    /// switch — repainted it. Measured on a Command Prompt pane: `cd` into
    /// `C:\Program Files` left the tab reading `BetterTerminal` while the prompt one
    /// line below it read `C:\Program Files>`, and it stayed that way indefinitely.
    ///
    /// It was invisible while `window_title` was the layer that named things, and
    /// every profile has it: a PowerShell tab is folder-named too. What made it
    /// surface now is Command Prompt, whose only report *is* the folder.
    ///
    /// `holds_the_keyboard` is [`crate::runtime::terminal::seat_holds_the_keyboard`] already answered for this
    /// pane — the four bits are the window's and the tab's, and a leaf can supply
    /// none of them about itself.
    pub(crate) fn drain_shell_output(&mut self, holds_the_keyboard: bool) -> Result<DrainOutcome> {
        if self.life.pty().is_none() {
            return Ok(DrainOutcome::default());
        }
        let name_before = self.name_evidence();
        // Told on every turn rather than at each of the half-dozen places a theme,
        // a scheme or a scheme *file* can change, because a list of those places is
        // a list somebody has to remember to extend. The call is a comparison and a
        // nineteen-colour copy; it queues bytes only when the canvas actually moved
        // and only for a pane that asked to hear about it (DEC 2031).
        hang_watch::during(hang_watch::Station::DrainPalette, || {
            self.session
                .set_color_palette(runtime::terminal_palette_in_force())
        });
        let mut changed = false;
        // **One slice, and then back to the caller that is holding the clock.**
        //
        // This was `loop { read; if empty { break } ; feed }`, and the exit it named
        // is one a busy pane never reaches. The read is
        // [`bt_pty::OutputRing::try_pop`] over a one-MiB ring that a *reader thread*
        // refills while this runs, so "the ring is empty" is a question about one
        // instant, and while the child prints at least as fast as `feed_at` absorbs
        // it that instant never arrives. Measured on 2026-08-24, release build, one
        // pane running `for(;;){ [Console]::Out.WriteLine('x'*4000) }` and nothing
        // else — no second pane, no page, nobody touching the frame: the window
        // stopped answering **two seconds** after launch and never answered again,
        // one core burned flat, ~35 MB/s of memory on top, `IsHungAppWindow` true
        // and the window thread `Running` — not blocked on anything, simply never
        // returning. That is the whole of the "drag it bigger and the program dies"
        // report: hosting a page takes a frame from 26 ms to 50 ms, so a pane that
        // stays just ahead of the terminal at rest falls behind while the frame is
        // being dragged, and once it is behind the loop stops terminating.
        //
        // The budget is not a number invented here. [`bt_pty::TERM_READ_QUANTUM`] is
        // *already* "the serialized Term actor quantum" of `DESIGN.md` §1.3 — the
        // unit of output one turn is meant to carry — and `try_pop` already takes at
        // most one of them. So the fix is to stop asking for a second one on the
        // same turn, and to say out loud that more is owed.
        //
        // Nothing is dropped and nothing waits on a clock: the leftover is answered
        // on the very next turn, which [`Runtime::drain_pty`] guarantees by raising
        // the wake. A pane that outruns the window is throttled by the ring and the
        // pipe behind it, which is what backpressure is for and what the ring was
        // built to do.
        //
        // **What T-DRAIN-BURST changed is the size of the ask, and nothing else in
        // this function.** A quantum bounds a turn in *bytes*, and the owner's
        // diagnostics log says what that is worth: holds of 4386, 2791, 1862 and
        // 3112 ms charged to `drain_pty`, page faults near zero beside them, while
        // a pane printed a build log. A number of bytes is not a length of time,
        // because the time a quantum costs is the time its *lines* cost — see
        // [`DRAIN_TURN_BUDGET`] for the account. So the read is a
        // [`bt_pty::TERM_READ_SLICE`] now, and the quantum is spent a slice at a
        // time by [`Runtime::drain_pty`], which looks at the clock in between. One
        // read per call is unchanged and load-bearing: the caller cannot stop a call
        // it is already inside, so the loop that repeats this one lives up there,
        // where the deadline is.
        let slice = hang_watch::during(hang_watch::Station::DrainRingRead, || {
            self.life
                .pty()
                .expect("PTY mode checked above")
                .read_output_slice()
        });
        let bytes = slice.bytes;
        hang_watch::counters(bytes.len(), 0, 0);
        // **Was this pane's picture under the program's own control across this slice?**
        //
        // A *counter* and not the deadline, and the difference was a defect: a 1,024-byte capped read
        // holding `BSU … ESU` whole opens and commits a block inside one feed, so the deadline is
        // `None` on both sides of it and a completed frame would have waited three milliseconds for
        // nothing. What is compared is how many updates this pane has committed — a question that
        // cannot fall between two samples. [`crate::coalesce`] declines to wait on either answer.
        let sync_commits_before = self.session.synchronized_update_commits();
        if !bytes.is_empty() {
            debug_assert!(bytes.len() <= bt_pty::TERM_READ_SLICE.get());
            // The drain brackets all of its slices with begin/end_feed_turn, so a
            // repaint's proven records stay protected until the whole turn settles.
            hang_watch::during(hang_watch::Station::DrainFeed, || {
                self.session
                    .feed_at(&bytes, Instant::now())
                    .context("apply PTY output")
            })?;
            hang_watch::during(hang_watch::Station::DrainReplies, || -> Result<()> {
                for reply in hang_watch::during(hang_watch::Station::DrainChannel, || {
                    self.session.take_pty_writes()
                }) {
                    runtime::write_pty_input(
                        self.input_target(),
                        &reply,
                        "return terminal protocol reply to PTY",
                    )?;
                }
                Ok(())
            })?;
            changed = true;
        }
        // Asked of the ring itself rather than guessed from the chunk's length: a
        // pop that happened to return exactly one quantum may have emptied it, and a
        // pop that returned less may already have been overtaken by the reader.
        let pending = hang_watch::during(hang_watch::Station::DrainRingStats, || {
            self.life
                .pty()
                .expect("PTY mode checked above")
                .ring_stats()
                .current_bytes
                > 0
        });
        // **Where the keyboard is, told to whoever subscribed to hear it** (DEC
        // 1004; attention plan slice A0.5). Told on every turn for the palette's
        // reason one screen up — the answer is four facts a window can move in a
        // dozen places — and the call is a comparison that queues bytes only when
        // the answer actually changed and only for a pane that asked.
        //
        // **After the feed and not beside the palette**, because the bit it consults
        // is written by the bytes just fed: ConPTY sends `\e[?1004h` ahead of the
        // first program, so a pane subscribes on the very turn it is born, and a
        // reconciliation that ran before the feed would owe that pane its opening
        // report until something else happened to wake the loop.
        hang_watch::during(hang_watch::Station::DrainKeyboardFocus, || {
            self.report_keyboard_focus(holds_the_keyboard)
        });
        // A canvas notification, a focus report, and any colour answer queued behind
        // them, are owed to a child that has said nothing — so the reply channel is
        // drained once more outside the read above, which only feeds when the child
        // speaks.
        hang_watch::during(hang_watch::Station::DrainReplies, || -> Result<()> {
            for reply in hang_watch::during(hang_watch::Station::DrainChannel, || {
                self.session.take_pty_writes()
            }) {
                runtime::write_pty_input(
                    self.input_target(),
                    &reply,
                    "return terminal protocol reply to PTY",
                )?;
            }
            Ok(())
        })?;
        // The one place a shell is heard to speak. Every leaf of every tab passes
        // through here on every turn of the loop, which is what lets a pane nobody
        // is watching keep an honest account of itself — the frame path cannot, and
        // never could: it runs for the focused pane of the tab on screen and for
        // nothing else.
        let outcome_parent = hang_watch::enter(hang_watch::Station::DrainMarks);
        let outcome = (|| {
            self.output_revision = runtime::output_revision(
                self.output_revision,
                changed,
                self.session.resize_finish_deadline().is_some(),
            );
            // **And the one line a restored pane is owed, typed at the moment there is a
            // prompt to type it at** (§7.54e ④ and ⑤).
            //
            // Here for the reason the command ledger below is here: this is the one place
            // every leaf of every tab passes through on every turn, so a pane nobody is
            // looking at is served too — and the fact this waits on is read off that very
            // ledger. **An open mark with nothing executed is a shell reading a line**
            // (`OSC 133;B` seen, no `C`), which is precisely "there is a prompt and the
            // cursor is on it"; writing before that would put the command inside a login
            // banner, or hand it to a shell still sourcing its profile.
            //
            // Taken rather than read, so one prompt receives it once.
            if self
                .session
                .command_marks()
                .last()
                .is_some_and(|mark| mark.executed.is_none() && mark.finished.is_none())
                && let Some((command, submit)) = self.take_typing()
            {
                let bytes = quake::typed_into_a_prompt(&command, submit);
                if !bytes.is_empty() {
                    runtime::write_pty_input(
                        self.input_target(),
                        &bytes,
                        "type a restored command at the prompt",
                    )?;
                }
            }
            // **A command ending is heard here or nowhere.** The ledger is the shell's
            // own account of itself (`OSC 133;D`), and this is the one place every leaf's
            // bytes pass through — so a `git commit` finished in a pane behind a Git page
            // is noticed whether or not that pane is the focused one.
            let finished = self
                .session
                .command_marks()
                .iter()
                .rev()
                .find(|mark| mark.finished.is_some())
                .map(|mark| mark.id);
            let ended = finished > self.last_finished_command;
            if ended {
                self.last_finished_command = finished;
            }
            // **And the first mark is heard here too**, for the same reason: it is
            // what gives this pane a rail, and a pane behind another tab earns one at
            // its first prompt exactly as the pane on screen does.
            let rail_began = self.hear_first_mark();
            let name_after = self.name_evidence();
            // **A keyboard flag a program asked for and Folio does not honour** is written to the
            // log the first time this session sees it (T-KEYBOARD-PROTOCOL, design note §3) — here,
            // because every leaf's bytes pass through here, the pane on screen or not.
            for line in self.session.take_keyboard_protocol_notes() {
                diagnostics::note(&line);
            }
            // **A pane whose PSReadLine is not Folio's after its profile ran** says so once, in the
            // log and nowhere else (T-INTEGRATION-INJECT-2-BUILD round 2), on the same road.
            for line in self.session.take_line_editor_notes() {
                diagnostics::note(&line);
            }
            Ok(DrainOutcome {
                // Taken here because this is the one place every leaf of every tab
                // passes through on every turn, which is the same sentence
                // `output_revision` and the command ledger above are written under: a
                // pane nobody is watching is exactly the pane whose notification matters.
                // The seat is filled in by `drain_tab_pty`, which is the level that knows
                // it.
                notifications: self
                    .session
                    .take_notifications()
                    .into_iter()
                    .map(|notification| (SeatId(0), notification))
                    .collect(),
                command_ends: self
                    .session
                    .working_directory()
                    .filter(|_| ended)
                    .map(Path::to_path_buf)
                    .into_iter()
                    .collect(),
                arrived: changed,
                pending,
                // **Bytes arrived and the transport did not say there was more**, folded here because a
                // slice's read boundary is visible nowhere else — see [`crate::coalesce`]. A pane whose
                // slice ended on a whole capped read is a pane a millisecond ahead of the rest of a
                // burst; a pane whose slice ended anywhere else has nothing to wait for, and says so.
                arrived_uncapped: changed && !slice.ends_capped,
                bytes: bytes.len(),
                // **The program named its own frame's end during this turn.** That frame is complete and
                // must not be made to wait behind a timer — however far inside one read the naming fell.
                sync_bracket_closed: runtime::synchronized_update_committed(
                    sync_commits_before,
                    &self.session,
                ),
                // **A block is open on this pane.** Asked of every pane and not only the one the frame
                // path composes: a sibling holding a block open is a sibling whose bytes the parser is
                // withholding, and a window that waited on its account would be waiting for a program
                // that has already said where its frame ends.
                sync_open: self.session.synchronized_update_deadline().is_some(),
                // A leaf cannot know whether it is the one the frame path will compose;
                // that is a fact about the tab, and [`drain_tab_pty`] is where it is
                // known and where this is filled in.
                arrived_off_focus: false,
                renamed: name_after != name_before,
                moved: name_after.1 != name_before.1,
                rail_began,
            })
        })();
        hang_watch::at(outcome_parent);
        outcome
    }
}

/// **A test's hold on the session's facts** (A15): fixtures set a state up and tests reach into
/// the terminal model the way a scripted child would. Test builds only, so no road of the product
/// can write past the façade with them.
/// **A pane's birth, read and never written** (A15 fix round): its seed, its probe input and what
/// it waits for. `PaneBirth` holds typed bytes through `&self`, so it is not lent; this is.
#[derive(Clone, Copy)]
pub(crate) struct BirthReading<'a> {
    birth: &'a PaneBirth,
}

impl<'a> BirthReading<'a> {
    /// The seed the pane is born from.
    pub(crate) fn birth_seed(self) -> &'a LeafSeed {
        &self.birth.seed
    }

    /// The bytes a `BT_PROBE_INPUT` pane is given, if it is one.
    pub(crate) fn birth_probe_input(self) -> &'a Option<Vec<u8>> {
        &self.birth.probe_input
    }

    /// What the birth waits for.
    pub(crate) fn birth_wait(self) -> &'a BirthWait {
        &self.birth.waiting
    }
}

/// **The façade's interior-mutable parts, spent only here** (A15 fix round). `PtySession` writes,
/// resizes, clears and drains through `&self`; `PaneBirth` and `PasteHold` hold bytes through
/// `&self`; `LeafWake` rebinds through `&self`. So none of them is lent, not even shared: the
/// product reads them through the observations below and acts on them through the operations
/// below, each the façade's, in the order and with the admission the runtime's own calls had.
impl ShellSession {
    /// Whether a shell is running behind this pane (its pseudoconsole is open).
    pub(crate) fn has_shell(&self) -> bool {
        self.life.pty().is_some()
    }

    /// **This pane's birth, for reading** ([`BirthReading`]), while it is in one.
    pub(crate) fn birth_reading(&self) -> Option<BirthReading<'_>> {
        self.life.birth().map(|birth| BirthReading { birth })
    }

    /// **What was typed into this pane's birth, handed to `born`** — the pane or successor made
    /// again from it — ahead of anything typed after ([`runtime::deliver_held_input`]).
    pub(crate) fn hand_birth_input_to(
        &self,
        born: &ShellSession,
        note: impl FnMut(&str),
    ) -> Result<()> {
        match self.life.birth() {
            Some(birth) => runtime::deliver_held_input(birth, born.input_target(), note),
            None => Ok(()),
        }
    }

    /// Whether this pane is in birth: its shell is being decided or started.
    pub(crate) fn in_birth(&self) -> bool {
        self.life.birth().is_some()
    }

    /// Which pseudoconsole the running shell is on ([`PtySession::conpty_kind`]); a pane with no
    /// shell is on none.
    pub(crate) fn shell_conpty_kind(&self) -> bt_pty::ConPtyKind {
        self.life
            .pty()
            .map_or(bt_pty::ConPtyKind::NotConPty, PtySession::conpty_kind)
    }

    /// Where the running shell's pseudoconsole came from ([`PtySession::conpty_source`]), said.
    pub(crate) fn shell_conpty_source(&self) -> Option<String> {
        self.life.pty().map(|pty| pty.conpty_source().to_string())
    }

    /// Whether a silent birth death's last-resort shell has answered: its landing is due.
    pub(crate) fn birth_death_fallback_answered(&self) -> bool {
        self.life
            .falling_back()
            .is_some_and(|pending| pending.landing.shell.answered())
    }

    /// The running shell's age at `now` ([`PtySession::age_at`]), if a shell is running.
    pub(crate) fn shell_age_at(&self, now: Instant) -> Option<Duration> {
        self.life.pty().map(|pty| pty.age_at(now))
    }

    /// Whether the running shell has said anything at all.
    pub(crate) fn shell_had_output(&self) -> bool {
        self.life
            .pty()
            .is_some_and(|pty| pty.output_bytes_received() != 0)
    }

    /// Whether everything the running shell said has been read ([`PtySession::output_is_drained`]).
    pub(crate) fn shell_output_is_drained(&self) -> bool {
        self.life.pty().is_some_and(PtySession::output_is_drained)
    }

    /// Whether the pane's life keeps its tab open ([`ShellLife::holds_its_tab`]).
    pub(crate) fn life_holds_its_tab(&self) -> bool {
        self.life.holds_its_tab()
    }

    /// How long ago the shell's exit was first seen, if it has been.
    pub(crate) fn shell_exit_age(&self) -> Option<Duration> {
        self.life.exit_age()
    }

    /// Whether the running shell carries `bt-pty`'s birth fallback
    /// ([`PtySession::has_birth_fallback`]).
    pub(crate) fn shell_has_birth_fallback(&self) -> bool {
        self.life.pty().is_some_and(PtySession::has_birth_fallback)
    }

    /// **Bytes offered to this pane's shell, or to the shell being born** ([`runtime::offer_pty_input`]):
    /// a program's reply, the window's repair, what was held behind a paste. Never behind a paste.
    pub(crate) fn offer_input(&self, bytes: &[u8], what: &'static str) -> Result<PtyInput> {
        runtime::offer_pty_input(self.input_target(), bytes, what)
    }

    /// [`Self::offer_input`] with the answer let go ([`runtime::write_pty_input`]).
    pub(crate) fn write_input(&self, bytes: &[u8], what: &'static str) -> Result<()> {
        runtime::write_pty_input(self.input_target(), bytes, what)
    }

    /// **The person's own input** — a key, an input-method commit, a mouse report: behind the
    /// paste this pane is owed while one is, else to the shell or the shell being born.
    pub(crate) fn write_person_input(&self, bytes: &[u8], what: &'static str) -> Result<()> {
        runtime::write_pty_input(self.person_input_target(), bytes, what)
    }

    /// **What was typed while the shell was being born, handed to it now**
    /// ([`runtime::deliver_held_input`]): `birth` is the birth this pane's landing took.
    pub(crate) fn deliver_birth_input(
        &self,
        birth: &PaneBirth,
        note: impl FnMut(&str),
    ) -> Result<()> {
        runtime::deliver_held_input(birth, self.input_target(), note)
    }

    /// **The shell's own screen buffer cleared, keeping the cursor's row**
    /// ([`PtySession::clear_host_buffer`]): `None` when there is no shell to ask.
    pub(crate) fn clear_shell_host_buffer(&self) -> Option<Result<bool, bt_pty::PtyError>> {
        self.life.pty().map(|pty| pty.clear_host_buffer(true))
    }

    /// Whether the person's input waits behind a paste this pane is owed.
    pub(crate) fn holds_a_paste(&self) -> bool {
        self.paste_hold.is_some()
    }

    /// The pastes whose places this pane's hold keeps ([`clipboard_lane::PasteHold::pastes`]).
    pub(crate) fn paste_places_held(&self) -> Vec<clipboard_lane::ClipboardId> {
        self.paste_hold
            .as_ref()
            .map_or_else(Vec::new, clipboard_lane::PasteHold::pastes)
    }

    /// Whether the hold has grown past its cap ([`clipboard_lane::PasteHold::over_the_cap`]).
    pub(crate) fn paste_hold_over_the_cap(&self) -> bool {
        self.paste_hold
            .as_ref()
            .is_some_and(clipboard_lane::PasteHold::over_the_cap)
    }

    /// The reader thread's wake for a new child of this pane, if the pane has a wake.
    pub(crate) fn wake_for_a_new_child(&self) -> Option<bt_pty::OutputWake> {
        self.wake.as_ref().map(LeafWake::output)
    }

    /// **This shell now nudges the window `signal` raises** — the one rebinding a move makes.
    pub(crate) fn rebind_wake(&self, signal: &PtyWakeSignal) {
        if let Some(wake) = &self.wake {
            wake.rebind(signal);
            debug_assert!(
                Arc::ptr_eq(&wake.bit(), &signal.raised),
                "F1b: a moved shell must nudge the window it is now in"
            );
        }
    }
}

#[cfg(test)]
impl ShellSession {
    /// [`Self::take_resize_reanchor_input`], read against the prompt state a test names rather
    /// than the one the terminal reports.
    pub(crate) fn take_resize_reanchor_input_for_test(
        &mut self,
        prompt_the_shell_opened: bool,
    ) -> Option<&'static [u8]> {
        runtime::take_psreadline_resize_reanchor_input(
            ResizeReanchor {
                pending: &mut self.pending_psreadline_resize_reanchor,
                integration: self.launch.integration,
            },
            prompt_the_shell_opened,
        )
    }

    /// A committed resize to `next`, with no shell told, the grids moved as [`Self::release_due_size`]
    /// moves them; `own_reanchor` spends the pane's own reanchor debt, else a throwaway one under
    /// no integration.
    pub(crate) fn commit_resize_for_test(
        &mut self,
        next: GridSize,
        physical: PhysicalSize<u32>,
        at: Instant,
        own_reanchor: bool,
    ) -> LeafResizeCommit {
        let mut throwaway = false;
        let reanchor = if own_reanchor {
            ResizeReanchor {
                pending: &mut self.pending_psreadline_resize_reanchor,
                integration: self.launch.integration,
            }
        } else {
            ResizeReanchor {
                pending: &mut throwaway,
                integration: profiles::Integration::None,
            }
        };
        let commit = commit_leaf_resize(
            &mut self.session,
            None,
            reanchor,
            ReleaseGrids {
                local: self.grid,
                conpty: self.conpty_grid,
                next,
            },
            physical,
            at,
        )
        .expect("a resize with no shell to tell commits");
        self.grid = next;
        self.conpty_grid = next;
        commit
    }

    pub(crate) fn terminal_for_test(&mut self) -> &mut DualPlaneSession {
        &mut self.session
    }

    pub(crate) fn life_for_test(&mut self) -> &mut ShellLife {
        &mut self.life
    }

    pub(crate) fn launch_for_test(&mut self) -> &mut LaunchFacts {
        &mut self.launch
    }

    pub(crate) fn turn_account_for_test(&mut self) -> &mut agent_turns::TurnAccount {
        &mut self.turn_account
    }

    pub(crate) fn pending_paste_for_test(&mut self) -> &mut Option<PendingPaste> {
        &mut self.pending_paste
    }

    pub(crate) fn output_revision_for_test(&mut self) -> &mut u64 {
        &mut self.output_revision
    }

    pub(crate) fn last_seen_revision_for_test(&mut self) -> &mut u64 {
        &mut self.last_seen_revision
    }

    pub(crate) fn grid_for_test(&mut self) -> &mut GridSize {
        &mut self.grid
    }

    pub(crate) fn conpty_grid_for_test(&mut self) -> &mut GridSize {
        &mut self.conpty_grid
    }
}
