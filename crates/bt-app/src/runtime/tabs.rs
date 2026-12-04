//! `tabs` — moved out of `main.rs`'s `impl Runtime` blocks by
//! `scripts/dev/bt-app-move-topic.py`. Bodies unchanged.

use super::pointer::{Ending, Gone, Leaving, OwnerGone};
use crate::input::Keystroke;
use crate::runtime::mouse::recoverable_wheel_scroll_amount;
use crate::runtime::panes::end_leaves_of;
use crate::runtime::panes::probe_landing;
use crate::runtime::panes::tear_pane_into_tab;
use crate::runtime::windows::dirty_gate_names;
use crate::window_seam::prelude::*;
use crate::{
    BlankPage, BlankPageReturn, Drag, DragCarry, DragHandover, DragSource, DropLanding, Fading,
    FolderPick, FormulaSwitches, HandoverInto, LeafId, LeafSeed, MathHoverExit, MenuPaint,
    NewWindowPlan, PaneArrival, PaneMotion, Popup, PreviewRestore, PreviewSurface, RenameExit,
    RenameSubject, RowPayload, RowPayloadKind, Runtime, ShellLanding, TabCarry, TabClick,
    TabCloseAction, TabId, TabMenuState, TabPress, TabRename, TabSeed, TabState, TabSurface,
    TablePaint, TearOut, TerminalPane, attention_trace, create_tab_state, diagnostics,
    exit_diagnostics, finish_leaf_birth, float, notify, partition_clamped,
    presentation_physical_size, preview, profiles, pty_door, restore, scrollback_quota, seats,
    seed, settle_pin_partition, settling, solve_seats, strip_insert_slot, webnav,
};
use crate::{
    LeafView, PaneMove, PreviewPanes, PreviewViewStore, TextScale, assemble_tab_state,
    mark_leaf_seen, webhost,
};
use anyhow::Context;
use anyhow::Result;
use bt_layout::{LayoutNode, SeatId, SeatLayout};
use bt_math::{MathRaster, MathRenderError};
use bt_pty::PtySession;
use bt_render::{FrameSource, FrameTrigger, Travel};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use winit::dpi::PhysicalPosition;
use winit::event::MouseScrollDelta;
use winit::keyboard::{Key, NamedKey};
use winit::window::WindowId;

/// A shell that ends before this age never became a usable pane. PowerShell 7 reaches a prompt in
/// about 0.4 s on a fast machine and in under 3 s on slow ones; a person cannot type `exit` into a
/// pane that has not shown a prompt.
const BIRTH_GRACE: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum BirthDeathDisposition {
    FallBack,
    Keep,
}

fn birth_death_disposition(
    elapsed: Duration,
    had_output: bool,
    has_fallback: bool,
) -> Option<BirthDeathDisposition> {
    (elapsed <= BIRTH_GRACE).then_some(if !had_output && has_fallback {
        BirthDeathDisposition::FallBack
    } else {
        BirthDeathDisposition::Keep
    })
}

fn tab_has_ended(any_pty: bool, any_live: bool) -> bool {
    any_pty && !any_live
}

/// Name what the reaper did with each ordinary exit once the turn's retirements are known. A
/// birth death was decided where it was collected — its pane stays, whatever else the turn
/// retires — so its disposition is left as it was written.
fn settle_exit_dispositions(
    exits: &mut [(usize, exit_diagnostics::ShellExit)],
    retired_tabs: &BTreeSet<usize>,
    active: usize,
    active_retires_panes: bool,
) {
    for (index, exit) in exits {
        if matches!(
            exit.disposition,
            exit_diagnostics::ShellExitDisposition::BirthDeathFellBack(_)
                | exit_diagnostics::ShellExitDisposition::BirthDeathPaneKept
                | exit_diagnostics::ShellExitDisposition::SystemEndedPaneKept
                | exit_diagnostics::ShellExitDisposition::HandedBack
        ) {
            continue;
        }
        exit.disposition = if retired_tabs.contains(index) {
            exit_diagnostics::ShellExitDisposition::TabRetired
        } else if *index == active && active_retires_panes {
            exit_diagnostics::ShellExitDisposition::PaneRetired
        } else {
            exit_diagnostics::ShellExitDisposition::TabKept
        };
    }
}

/// Leave a birth death's transcript in place and append the one-line face that explains it:
/// `{program} exited at birth (code {code}, {ms} ms).` — for a death in the first seconds, the code
/// and the age are the point.
pub(super) fn keep_birth_death_face(
    leaf: &mut crate::ShellSession,
    exit: &exit_diagnostics::ShellExit,
    had_output: bool,
) -> Result<()> {
    let program = exit
        .program
        .as_deref()
        .and_then(Path::file_name)
        .filter(|name| !name.is_empty())
        .map_or_else(
            || "<unknown>".to_owned(),
            |name| name.to_string_lossy().into_owned(),
        );
    let code = exit
        .code
        .map_or_else(|| "none".to_owned(), |code| code.to_string());
    let face = format!(
        "{program} {} (code {code}, {} ms).",
        crate::i18n::Text::ShellBirthDeath.text(),
        exit.elapsed.as_millis()
    );
    keep_face(leaf, &face, had_output)
}

/// **Whether a shell's exit was the system ending the session** (plan row 191): its code is the
/// one a console process is ended with when its session ends
/// ([`bt_platform::session_end::SYSTEM_ENDED_EXIT_CODE`]). Such a shell did not end itself, and
/// its pane is not the reader's to have closed.
fn ended_by_the_system(code: Option<u32>) -> bool {
    code == Some(bt_platform::session_end::SYSTEM_ENDED_EXIT_CODE)
}

/// **Whose end a child's exit was, as the registry is told it** (the note's §2.3, §2.7): the
/// system's when its code says the system ended the session ([`ended_by_the_system`]) — the
/// registry then keeps the record with the pane (plan row 191) and the end asks nothing — and the
/// child's own otherwise, which consumes the record (row 195). The registry computes what the end
/// asks of the pane from its own run state; the code is this adapter's to judge.
pub(crate) fn exit_cause(code: Option<u32>) -> bt_workbench::session::ExitCause {
    if ended_by_the_system(code) {
        bt_workbench::session::ExitCause::System
    } else {
        bt_workbench::session::ExitCause::Own
    }
}

/// **The last-resort shell's reservation, and what it is told** (the note's §2.4): a `Fallback`
/// child reserved in `session`, and the three pane variables carrying that child's own attention
/// capability, which `bt_pty::BirthFallback::spawn_last_resort` sets on the kept command in place
/// of the dead child's (none of them when `endpoint` is absent, as at every spawn). `None` when the
/// session may not have a child now.
pub(crate) fn reserve_fallback(
    endpoint: Option<&'static str>,
    registry: &mut crate::SessionRegistry,
    session: bt_workbench::session::SessionId,
    pane: crate::LeafId,
) -> Option<(bt_workbench::session::Reservation, bt_pty::PaneVariables)> {
    let token = registry
        .reserve_child(
            session,
            bt_workbench::session::ChildPurpose::Fallback,
            crate::fresh_child_credentials(),
            // The last resort is a shell, and no resume: whatever the child that died at birth was
            // about an agent ended with it.
            bt_workbench::session::ChildProgram::Shell,
            None,
        )
        .ok()?;
    let environment = crate::child_pane_environment(endpoint, pane, registry, &token);
    Some((token, environment))
}

/// **Leave the transcript of a shell the system ended in place and append the one-line note that
/// says so** (plan row 191): `Ended by the system at shutdown`, and nothing else — the code and
/// the age are on the exit's `diagnostics.log` line (the owner's ruling, 2026-11-03: a shell that
/// ran for hours is not explained by its milliseconds). The pane is kept, without a shell, until
/// it is restarted or closed, and its tab is not retired.
fn keep_system_ended_face(leaf: &mut crate::ShellSession, had_output: bool) -> Result<()> {
    keep_face(
        leaf,
        crate::i18n::Text::ShellEndedBySystem.text(),
        had_output,
    )
}

/// The one-line face both kept deaths append, after the shell's own output when it wrote any,
/// and the pane's life moved to Kept.
fn keep_face(leaf: &mut crate::ShellSession, said: &str, had_output: bool) -> Result<()> {
    leaf.keep_with_face(said, had_output)
}

/// What the landing of a birth death's in-place fallback leaves the runtime to say.
pub(super) enum BirthDeathLanding {
    /// The last-resort shell has not answered yet.
    Waiting,
    /// It took the pane; the exit line names the fallback.
    FellBack(exit_diagnostics::ShellExit),
    /// It could not start: the pane is kept with its face, and the error is owed a line.
    Kept(exit_diagnostics::ShellExit, String),
}

/// Land a silent birth death's last-resort shell in its pane, or keep the pane when it failed.
///
/// The birth-death edges of a pane's life (`ShellLife`: falling back, kept) are taken by the reaper
/// and here; the shell itself is seated by the birth road (`land_birth_death_fallback_shell`),
/// whose landing leaves the exit behind.
pub(super) fn land_birth_death_fallback(
    leaf: &mut crate::TerminalPane,
    registry: &mut crate::SessionRegistry,
    replay: &mut Vec<crate::attention_wire::Message>,
) -> Result<BirthDeathLanding> {
    let Some(mut pending) = leaf.session.take_birth_death_fallback() else {
        return Ok(BirthDeathLanding::Waiting);
    };
    let Some(answer) = pending.landing.shell.take() else {
        leaf.session.shell_falls_back(pending);
        return Ok(BirthDeathLanding::Waiting);
    };
    let token = match std::mem::take(&mut leaf.child) {
        crate::PaneChild::Reserved(token) => Some(token),
        other => {
            leaf.child = other;
            None
        }
    };
    match answer.session {
        // **A last resort no reservation stands for was abandoned** (decided by A3 (A3b)): a
        // *Restart shell* borne over the falling-back pane aborted it. Its shell is retired
        // through the door and never installed; the pane keeps its face until the restart's
        // successor takes its place.
        Some(Ok(pty)) if token.is_none() => {
            bt_pty::retire_session(pty);
            pending.exit.disposition = exit_diagnostics::ShellExitDisposition::BirthDeathPaneKept;
            keep_birth_death_face(&mut leaf.session, &pending.exit, false)?;
            Ok(BirthDeathLanding::Kept(
                pending.exit,
                "a restart was asked for while it was being born".to_owned(),
            ))
        }
        Some(Ok(mut pty)) => {
            // **The fallback's child is committed as every landed child is** (the note's §2.4):
            // it supersedes the child that died, whose credentials were refused at its exit.
            if let Some(token) = token {
                let probed = probe_landing(&mut pty);
                match registry.commit_child(token, probed) {
                    Ok(commit) => {
                        leaf.child = crate::PaneChild::Committed(commit.incarnation);
                        replay.extend(commit.replay);
                    }
                    Err(_) => {
                        bt_pty::retire_session(pty);
                        pending.exit.disposition =
                            exit_diagnostics::ShellExitDisposition::BirthDeathPaneKept;
                        keep_birth_death_face(&mut leaf.session, &pending.exit, false)?;
                        return Ok(BirthDeathLanding::Kept(
                            pending.exit,
                            "its session ended before it landed".to_owned(),
                        ));
                    }
                }
            }
            let crate::BirthDeathFallback { landing, exit } = pending;
            land_birth_death_fallback_shell(leaf, pty, landing)?;
            Ok(BirthDeathLanding::FellBack(exit))
        }
        refused => {
            if let Some(token) = token {
                let _ = registry.abort_child(token);
            }
            // A last resort carries no folder to find gone, so its birth always asks `bt-pty`;
            // an answer that started nothing is kept as a refused one is.
            let why = match refused {
                Some(Err(error)) => error.to_string(),
                _ => "nothing was started".to_owned(),
            };
            pending.exit.disposition = exit_diagnostics::ShellExitDisposition::BirthDeathPaneKept;
            keep_birth_death_face(&mut leaf.session, &pending.exit, false)?;
            Ok(BirthDeathLanding::Kept(pending.exit, why))
        }
    }
}

impl<B: Backend> Runtime<'_, B> {
    /// The `+`'s verb: a tab on the default profile, which is what the button's
    /// own tooltip promises in the mock-up (`New tab (${defaultProfile().title})`).
    ///
    /// `Ctrl+Shift+N` is the same verb through the same door (mock-up 6034,
    /// `docs/DESIGN.md` §247): the chord opens the default and never the picker,
    /// so there is one sentence about what "new tab" means rather than a button's
    /// and a key's.
    pub(in crate::runtime) fn new_tab(&mut self) -> Result<()> {
        let profile = self.default_profile_id();
        self.new_tab_with_profile(&profile, None)
    }

    /// **A tab, seeded from a leaf the caller names** (丙2, `Duplicate tab`).
    ///
    /// Every door onto a new tab used to be [`Self::new_tab_with_profile`], and
    /// that function took its seed from *the pane you are looking at* — which is
    /// the right question for the `+`, for a picker row and for
    /// `New terminal in folder…`, because all three are asked from where the
    /// reader is standing. `Duplicate tab` is asked about a tab that is very
    /// often **not** the one on screen: a right press on a tab does not activate
    /// it (that is the ruling this menu is built on), so the seed has to travel
    /// with the subject rather than be re-derived from the focus.
    ///
    /// So the seeding source is a parameter and the old signature is a wrapper
    /// that supplies the focused leaf — one implementation of "make a tab",
    /// which is §7.1.6e's rule, rather than a second one that would drift the
    /// day the seed grows a third field.
    ///
    /// **The pair travels together and is taken from one leaf**, which is the
    /// rule [`new_tab_cwd`] already states: a profile from one pane and a folder
    /// from another describes a pane that does not exist.
    pub(in crate::runtime) fn new_tab_seeded_from(
        &mut self,
        profile: &str,
        place: Option<PathBuf>,
        source_profile: &str,
        source_cwd: Option<profiles::SeedPlace>,
        environment: Option<crate::cli::CarriedEnvironment>,
    ) -> Result<()> {
        // No assertion that the table still holds this id, and that is the point
        // of the id: `Duplicate tab` names the profile the source pane is
        // *running*, and a reader may have deleted that row while the pane went
        // on running it. The seed carries the id either way and the spawn
        // degrades on it once, where the reader can be told (`startable_profile`).
        let render_physical =
            presentation_physical_size(self.window.renderer.presentation_geometry());
        let wake = &self.window.pty_wake;
        let id = self.app.tab_ids.mint();
        // A lone terminal is `Seats::lone_terminal`'s own seat id, so the map is
        // that one entry — or empty, when the shell you are looking at has never
        // named a folder.
        let seats = seats::Seats::lone_terminal();
        let leaves = BTreeMap::from([(
            seats.identity(),
            new_tab_leaf_seed(
                profile,
                place.as_deref(),
                source_profile,
                source_cwd.as_ref(),
            ),
        )]);
        let born = LeafView::at(&mut self.app.gpu, &self.window.renderer, TextScale::ACTUAL)?;
        // Read before the call, which lends the registry out of `self.app`.
        let default_profile_id = self.default_profile_id();
        let rail_posture = self.rail_posture();
        let platform_chrome = self.platform_chrome();
        let (tab, _) = create_tab_state(
            id,
            seats,
            born,
            &self.window.renderer,
            render_physical,
            wake,
            &mut self.app.session_registry,
            None,
            &leaves,
            // A new tab is one terminal and nothing else — no files leaf to
            // root, so nothing to say about one, and no preview pane either.
            &BTreeMap::new(),
            &PreviewRestore::default(),
            // What a launch carried, or a duplicated tab had, belongs to the new tab; nothing
            // for any other new tab.
            TabSeed {
                carried_environment: environment,
                ..TabSeed::default()
            },
            &self.app.profile_programs,
            &default_profile_id,
            &self.app.settings_store.loaded().default_profile,
            self.window.size_policy,
            // The posture and not the stored preference, for
            // [`Self::resolve_seat_layout`]'s reason: a tab born while the card
            // column is up is born into a stage that starts a column-width
            // further in.
            rail_posture,
            platform_chrome,
            FormulaSwitches::from_settings(self.app.settings_store.loaded()),
            scrollback_quota(self.app.settings_store.loaded().scrollback_lines),
            self.app.settings_store.loaded().line_wrapping,
        )?;
        self.window.tabs.push(tab);
        self.apply_window_min_inner_size()?;
        self.activate_tab(self.window.tabs.len() - 1, true)
    }

    /// Scroll the strip until `index` is wholly on screen, and report whether
    /// anything moved.
    ///
    /// The verb that needs it is activation: a tab you have just switched to, or
    /// have just made, is the one thing in the strip that must not be off-screen.
    /// Everything else the strip does about scrolling, it does because the wheel
    /// asked.
    pub(crate) fn reveal_tab(&mut self, index: usize) -> bool {
        let scale = self.window.renderer.scale_factor() as f32;
        let width = self
            .window
            .renderer
            .presentation_geometry()
            .swapchain_size
            .0 as f32;
        let scrolled = seats::tab_scroll_to_reveal(
            width,
            scale,
            self.platform_chrome(),
            self.window.tabs.len(),
            self.window.active_tab,
            self.window.tab_scroll,
            index,
        );
        let moved = scrolled != self.window.tab_scroll;
        self.window.tab_scroll = scrolled;
        moved
    }

    pub(crate) fn activate_tab(&mut self, index: usize, force: bool) -> Result<()> {
        if index >= self.window.tabs.len() || (!force && index == self.window.active_tab) {
            return Ok(());
        }
        // **The gesture the tab in front was holding leaves with it** (T-POINTER-CAPTURE R-9,
        // off the glass), and first of all: a divider puts back the ratio it was moving, read off
        // this tab's seats, and a press handed to a program is told its button came up while its
        // pane is still the one on the glass. A drag in the hand is not this tab's — the spring
        // that brought it here is the drag's own aim.
        if index != self.window.active_tab {
            self.end_capture(Ending::OffTheGlass(Leaving {
                tab: self.id,
                kept: None,
            }))?;
        }
        // **A formula's hover goes with the tab it was in** (audit 2026-09-15,
        // RB-3), and **before** the assignment below: `set_hovered_math` sweeps
        // the *active* tab's leaves, so a clear run after this line would sweep
        // the tab arriving and leave the block in the tab departing still lit —
        // it would be wearing its ground on the day the reader came back to it.
        //
        // Above `hover_pane = None` a dozen lines down for the same reason it is
        // above the assignment: the sweep asks which pane the pointer is in.
        self.leave_hovered_math(Instant::now(), MathHoverExit::BandLeftTheScreen)?;
        self.window.active_tab = index;
        // Looking at a tab is what answers every claim it was making, so the
        // dot goes out here — the unread mark, the bell and the failure all at
        // once, because "the user has now seen this tab" is one event and not
        // three. Ordered with the assignment above, not with the drawing below:
        // the strip is rebuilt from this state at the end of this function, and
        // a tab that became active while still counting as unread would flash
        // its own dot on the way in.
        self.window.tabs[index].mark_seen();
        // **And the same look, put to the ledger, which answers it with nothing** (`attention` plan
        // §10.9, red line 11). It is written rather than left out because the two mechanisms are
        // one sentence apart and the difference between them is the whole ruling: a look spends a
        // *latch*, and a standing request is not a latch — it is a sentence the program is still
        // saying, and only the program or an answer ends it. 看一眼阻塞的 agent 不解除阻塞.
        self.mark_attention_seen(index);
        // Ordered after the assignment on purpose: the tab being revealed is the
        // active one, and an active tab is measured with the skirt only an active
        // tab has.
        self.reveal_tab(index);
        let _ = self.window.pending_frames.take();
        self.window.last_presented_frame = None;
        self.window.preedit = None;
        self.window.seat_pointer = seats::ChromePointer::default();
        self.window.hyperlink_hover.clear();
        self.window.peek_hover.clear();
        self.window.renderer.set_peek_overlay(None);
        self.window.hover_pane = None;
        self.window.underlined_image_reference = None;
        // **A tab switch takes every menu with it** (user ruling 2026-08-25,
        // B10). A popup is a question about the surface it was raised over, and
        // this line is that surface leaving the glass.
        //
        // It had to be said out loud because §7.1.5a′ had already made the
        // symptom invisible: each of the eight folds to `None` off screen, so a
        // `⌄` left open on the tab you stepped away from drew nothing, took no
        // key, and was still open when you came back. The state outlived the
        // gesture that raised it and there was no frame in between that said so.
        self.close_every_popup();
        // **A tab switch closes the capsule and keeps what was typed** (D-8,
        // user ruling 2026-08-16, which is the prototype's behaviour said out
        // loud rather than a change to it).
        //
        // Closes, because "one search, one pane" cannot survive a capsule left
        // standing on a pane that is no longer on screen: its hits would go on
        // being rebuilt against a transcript nobody is looking at, and coming
        // back to the tab would find a count that had moved for reasons the
        // reader never saw. Keeps the query, because `close` does not touch the
        // field — so `Ctrl+F` on the way back is a continuation and not a fresh
        // start, which is exactly what a "staying state" owes a reader who
        // stepped away for a moment.
        let _ = self.close_search();
        // **U8 — you do not glide a layout you were not looking at.**
        //
        // A FLIP is the difference between where a pane *was drawn* and where it
        // belongs, and the tab arriving was not drawn: whatever split, close or
        // drop happened in it happened off screen, possibly minutes ago and
        // possibly at another window size. Carrying the tween across would open
        // the tab on rectangles nobody has ever seen and glide them to the ones
        // the solver has. The revision is adopted rather than reset, so the next
        // structural edit in *this* tab is the next thing that animates.
        self.window.pane_motion = PaneMotion::default();
        self.window.pane_motion_revision = self.seats.structure_revision();
        let render_physical =
            presentation_physical_size(self.window.renderer.presentation_geometry());
        self.resolve_seat_layout(render_physical);
        self.resize_leaves_to_layout(Instant::now(), "resize activated tab to its seat layout")?;
        self.sync_math_layout_key();
        self.want_title();
        self.refresh_chrome();
        self.mark_session_dirty(Instant::now());
        self.publish_frame(FrameTrigger {
            occurred_at: Instant::now(),
            source: FrameSource::Expose,
        })
    }

    /// Close the tab at `index` by a verb: the window's only tab asks the window's close as
    /// [`OwnCloseRoad::FinalTab`](bt_platform::close_road::OwnCloseRoad::FinalTab).
    pub(in crate::runtime) fn close_tab(&mut self, index: usize) -> Result<()> {
        self.close_tab_by(index, bt_platform::close_road::OwnCloseRoad::FinalTab)
    }

    /// **A tab leaving this window for another ends the gestures it takes with it**
    /// (T-POINTER-CAPTURE R-9; 0.4.10 plan row 103, re-review R-N3), before
    /// `FolioApp::transfer_tab` takes it out and while it is still here to be read, as every door
    /// that changes the tab ends the capture first.
    ///
    /// The window's only tab takes the window with it: the move empties it and shuts it, so every
    /// gesture it holds is cancelled now, the cancel `close_window` would say — said while there is
    /// still a tab in front for a divider's ratio, a floating window's cursor or a drag's way home
    /// to be read on, which the emptied window no longer has. Any other tab takes what was about
    /// it (owner gone): its press, the tab itself in the hand, or anything held on one of its
    /// panes.
    pub(crate) fn let_go_of_a_tab_moving_out(&mut self, tab: TabId) -> Result<()> {
        let empties_the_window = self.window.tabs.iter().all(|open| open.id == tab);
        if empties_the_window {
            self.end_capture(Ending::Cancel)
        } else {
            self.end_capture(OwnerGone(Gone::Tab(tab)));
            Ok(())
        }
    }

    /// Close the tab at `index`; when it is the window's only tab, the window's close is asked as
    /// Folio's own request by `road`, which rides in the message (0.4.10 plan row 103) — the
    /// shells' exit asks as [`OwnCloseRoad::ShellsExited`](bt_platform::close_road::OwnCloseRoad).
    pub(in crate::runtime) fn close_tab_by(
        &mut self,
        index: usize,
        road: bt_platform::close_road::OwnCloseRoad,
    ) -> Result<()> {
        if index >= self.window.tabs.len() {
            return Ok(());
        }
        // **Gate ② (P124)** — "the tab owns its buffer pool; the pool dies with
        // it", and the mock-up's note beside it records that this hole predates
        // the pool: closing a tab used to discard a dirty preview without a word.
        // Only "nothing to ask" closes: a gate raised here, or one already up
        // about something else, leaves the tab and its pool where they are
        // (ticket 58).
        if !self
            .raise_dirty_gate(restore::GateRequest::CloseTab(index))?
            .proceeds()
        {
            return Ok(());
        }
        // Item 6, asked on the way *in* rather than on the way out. There is no
        // tab left afterwards to ask, and the fact worth catching is that the tab
        // being taken apart was whole when it got here — `retire_all_shells`
        // walks `sessions`, so a shell that had come adrift from the tree would
        // be a ConPTY closed for a pane nobody could see, or one left running.
        debug_assert!(
            self.window.tabs[index].sessions_match_terminals(),
            "item 6: a tab closes with its shells still matching its tree"
        );
        // A tab that is going away takes its editor and its press with it. The
        // name is committed first rather than dropped, because closing is a blur
        // like any other and the seed the vault is about to record reads
        // `manual_name` — "输入到一半关掉,新名字进 Recent" is the same promise
        // §7.1.4 makes about closing the window.
        if self.window.rename.as_ref().is_some_and(|editor| {
            self.window
                .tabs
                .get(index)
                .is_some_and(|tab| Some(tab.id) == editor.tab())
        }) {
            self.finish_rename(RenameExit::Blur)?;
        }
        // And the gesture that was about it (T-POINTER-CAPTURE R-9, owner gone): its press, the
        // tab itself in the hand, or anything held on one of its panes.
        let closing = self.window.tabs[index].id;
        self.end_capture(OwnerGone(Gone::Tab(closing)));
        match tab_close_action(self.window.tabs.len(), self.window.active_tab, index) {
            TabCloseAction::CloseWindow => {
                self.request_window_close(road)
                    .context("request close after the final tab")?;
            }
            TabCloseAction::Keep { active_tab } => {
                let was_active = index == self.window.active_tab;
                // The one regular write path into the vault: closing is what
                // fills Recent (mock-up 3929). It happens before the tab is
                // taken apart, because the seed is read off the live session.
                //
                // A tab whose identity pane is a leaf this build cannot read
                // seeds nothing ([`TabState::seed`]) and therefore records
                // nothing: an unwritable row is not written rather than written
                // as a guess.
                let pages = self.window.tabs[index].preview_pages();
                if let Some(seed) = self.window.tabs[index].seed(&self.app.session_registry) {
                    self.app.recent.record(seed, pages, SystemTime::now());
                }
                let mut removed = self.window.tabs.remove(index);
                // **The ending step, for every leaf of the tab** ([`end_leaves_of`]): each place
                // given up, then each shell retired — every leaf's, not the focused one's, and
                // none of them waited for (T-PANE-CLOSE-OFF-THREAD).
                let place = self.window.place();
                let moving = self.cargo_in_flight();
                end_leaves_of(
                    [(index, &mut removed)],
                    &mut self.app.session_registry,
                    None,
                    moving.as_ref(),
                    |_| notify::desktop_reach(was_active, place),
                    &mut self.window.attention_next_place,
                    Instant::now(),
                    attention_trace::global(),
                );
                self.window.active_tab = active_tab;
                self.apply_window_min_inner_size()?;
                if was_active {
                    self.activate_tab(active_tab, true)?;
                } else {
                    self.refresh_chrome();
                    self.mark_session_dirty(Instant::now());
                    self.present_chrome_change()?;
                }
            }
        }
        Ok(())
    }

    /// Fit the open editor's draft into the box the strip has for it.
    ///
    /// The last step of building the strip rather than part of the loop above,
    /// because it is the one piece of tab content that depends on the strip's
    /// own geometry: the draft scrolls to keep its caret in sight, and "in
    /// sight" is a width that only exists once every tab has been given its
    /// share of the run. The measuring is here, beside the renderer, for exactly
    /// the reason the badge's is — only the font knows how wide a word is.
    pub(in crate::runtime) fn measure_open_rename(
        &mut self,
        tabs: &mut [seats::TabContent],
        scale: f32,
        width: f32,
    ) {
        let Some(tab_id) = self.window.rename.as_ref().and_then(TabRename::tab) else {
            return;
        };
        let Some(index) = self.window.tabs.iter().position(|tab| tab.id == tab_id) else {
            return;
        };
        let trailers = tabs.iter().map(|tab| tab.trailer).collect::<Vec<_>>();
        // **The box, on whichever axis the tab list is on.** The editor's window
        // onto its own draft is measured against the run it will actually be
        // drawn in, and the two axes give it very different ones: a strip tab is
        // as wide as its share of the run, a rail row is as wide as the panel
        // minus its trailing cluster. Measured against the strip's box while the
        // rail was on screen, the caret walked out of a box that was not there.
        //
        // Both branches answer the same pair — **the box the editor is drawn in**
        // and what size its text is set in — so everything below is one
        // arithmetic that never learns which axis it ran on. The whole box and
        // not its width, because the caret published to the IME needs the box's
        // top and bottom as well: the candidate list has to stand under the tab,
        // not over the letters.
        let measured = match self.window.rail.layout {
            seats::TabLayoutMode::Vertical => {
                let (_, height) = self.window.renderer.presentation_geometry().swapchain_size;
                let pinned = seats::pinned_run_len(&trailers);
                seats::rail_geometry(
                    height as f32,
                    scale,
                    self.platform_chrome(),
                    &trailers,
                    pinned,
                    self.window.rail_scroll,
                    self.sampled_rail(Instant::now()),
                )
                .and_then(|geometry| {
                    let row = geometry.tabs.get(index)?;
                    let content = tabs.get(index)?;
                    let right = seats::rail_title_right(
                        row,
                        content.pane_count,
                        content.badge_text_width,
                        scale,
                    );
                    (right > row.title[0]).then_some((
                        [row.title[0], row.body[1], right, row.body[3]],
                        bt_render::RAIL_TAB_FONT_LOGICAL_PX * scale,
                    ))
                })
            }
            seats::TabLayoutMode::Horizontal => {
                let geometry = seats::tab_strip_geometry(
                    width,
                    scale,
                    self.platform_chrome(),
                    &trailers,
                    self.window.active_tab,
                    self.window.tab_scroll,
                );
                geometry.tabs.get(index).and_then(|geometry_tab| {
                    let content = tabs.get(index)?;
                    let title_box = seats::tab_title_box(
                        geometry_tab,
                        content.pane_count,
                        content.badge_text_width,
                        scale,
                    )?;
                    Some((title_box, bt_render::WINDOW_TAB_FONT_LOGICAL_PX * scale))
                })
            }
        };
        let Some(content) = tabs.get_mut(index) else {
            return;
        };
        let Some((title_box, font_px)) = measured else {
            // A squeezed tab draws no title, so there is no box to be the editor
            // and nothing to show. The draft is not lost — it is still in
            // `self.rename`, and widening the window brings it back mid-word. A
            // rail row whose trailing cluster has eaten the whole run is the same
            // sentence on the other axis.
            content.edit = None;
            // And an editor with no box has no caret to publish: the IME is told
            // so rather than left holding the last rectangle this tab had.
            self.window.rename_caret_line = None;
            self.window.drawn_fields.name = None;
            return;
        };
        let box_width = title_box[2] - title_box[0];
        let caret_width = (seats::TAB_RENAME_CARET_LOGICAL_PX * scale)
            .round()
            .max(1.0);
        // Disjoint fields, split by hand: the editor owns where its window
        // starts and the renderer owns how wide a string is, and this is the one
        // place the two have to meet.
        let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
        let Some(editor) = self.window.rename.as_mut() else {
            return;
        };
        let mut shape = |text: &str| renderer.chrome_text_advances(gpu, text, font_px);
        let (fitted, drawn) = editor.fit(title_box[0], box_width, caret_width, true, &mut shape);
        let caret_px = fitted.caret_px;
        content.edit = Some(seats::TabEdit {
            placeholder: content
                .edit
                .take()
                .map(|edit| edit.placeholder)
                .unwrap_or_default(),
            caret_lit: self.window.rename_blink.visible(),
            ..fitted
        });
        // **Written here because here is the only place the box exists.** The
        // editor's rectangle is a function of the strip's own solve, which is
        // built and thrown away inside this pass; every other field in this
        // window can re-derive its caret from a layout the window keeps, and this
        // one cannot. So the painter records the line it drew and the IME reads
        // it — one derivation still, taken at the moment it is true.
        let x = (title_box[0] + caret_px).min(title_box[2] - caret_width);
        self.window.rename_caret_line = Some([x, title_box[1], x + caret_width, title_box[3]]);
        self.window.drawn_fields.name = Some(drawn);
    }

    /// **K124/N157 — the pane's stand-in in the strip**, and the slot it takes.
    ///
    /// `showDropPreview` (mock-up 6507-6546), which dresses the stand-in as the
    /// tab the pane *would become* — its own mark, its own short name — rather
    /// than as a blank gap. That is the whole reason the ghost goes transparent
    /// over the strip ([`DropLanding::shows_itself`]): the thing under the
    /// pointer and the thing in the slot would otherwise be two labels saying one
    /// name, and only one of them is saying where.
    ///
    /// It wears no pin, no `×` and no pane badge, and none of that is suppressed
    /// here: a stand-in is never the active tab and never hovered, and the strip
    /// already draws those three only for tabs that are. What it does say is
    /// [`seats::TabContent::landing`] at full strength, and that is a reuse rather
    /// than a coincidence — `.drop-preview` and `@keyframes tab-land`'s `from`
    /// are the same two declarations in the mock-up, an accent wash at 9% behind
    /// an inset accent ring at 45%. The slot the drop will fill and the tab that
    /// has just filled it are the same picture, which is what makes the landing
    /// read as the thing you were dragging coming to rest.
    pub(in crate::runtime) fn strip_stand_in(&self) -> Option<(usize, seats::TabContent)> {
        // **F2 — a visitor's stand-in, dressed out of the label that travelled.**
        //
        // The same slot, the same wash, the same picture; the only difference is
        // that the mark and the name arrive on the broker
        // ([`GhostFace`]) rather than being read out of a tab this window holds,
        // because the tab this window is about to be given is still in another
        // window's hands. Checked first because the two are never both set: the
        // pointer is over exactly one window.
        if let Some(foreign) = self.window.foreign.as_ref() {
            let DropLanding::StripExtract { slot } = foreign.landing? else {
                return None;
            };
            return Some((
                slot.min(self.window.tabs.len()),
                seats::TabContent {
                    title: foreign.face.text.clone(),
                    // Zero for a tab that does not exist here yet, exactly as the
                    // local stand-in answers zero — both draw nothing, and zero is
                    // the honest one.
                    pane_count: 0,
                    mark_kind: foreign.face.mark,
                    ..seats::TabContent::default()
                },
            ));
        }
        let drag = self.held_drag()?;
        let DropLanding::StripExtract { slot } = drag.landing? else {
            return None;
        };
        // **§7.1.1 — a row's stand-in is dressed as the tab it is about to
        // become**, which for a path is the whole of what there is to say: the
        // file's or folder's own name, and the mark of the one leaf that tab
        // will hold. `pane_mark` is read here for the same reason the pane arm
        // reads it — the ghost above the slot reads the very same call
        // ([`Runtime::drag_label`]), so the two are one picture of one payload.
        if let DragSource::Row(payload) = &drag.source {
            return Some((
                slot.min(self.window.tabs.len()),
                seats::TabContent {
                    title: payload.name.clone(),
                    pane_count: 0,
                    mark_kind: seats::pane_mark(
                        payload.kind.leaf_kind(),
                        None,
                        bt_render::chrome_palette(),
                    )
                    .0,
                    ..seats::TabContent::default()
                },
            ));
        }
        let DragSource::Pane(leaf) = drag.source else {
            return None;
        };
        // **Through the pane's own tab** (§7.1.6k): the spring may have moved the
        // view, and a stand-in dressed out of the tab now on screen would be
        // wearing a stranger's name — or, more likely, nothing at all.
        let tab = self.tab_state(leaf.tab)?;
        let seat = leaf.seat;
        let kind = tab.seats.tree().find_seat(seat)?.kind;
        // The name of the seat being torn out, from that seat's *own* shell.
        // Read through the tab it is leaving, and by id: the stand-in is dressed
        // as the tab this pane would become, and a pane that came back wearing a
        // sibling's name would be the drag pointing at the wrong room.
        let name = tab.terminal_name(seat);
        // And the same question asked of a files column, which answers with its
        // root rather than with its kind — otherwise a tree being torn out is
        // dressed as the word "Files" while the pane it came from says where it
        // is rooted, and the stand-in stops being a picture of the thing.
        let files_name = tab.files_head_name(seat);
        // And a preview's, by the same id and the same argument: a pane torn out
        // wearing a *sibling* preview's file name is the drag pointing at the
        // wrong document.
        let title = tab.preview_head_name(seat);
        Some((
            slot.min(self.window.tabs.len()),
            seats::TabContent {
                title: seats::seat_short_caption(
                    kind,
                    title.as_deref(),
                    name.as_deref(),
                    files_name.as_deref(),
                )
                .to_owned(),
                // A pane torn into its own tab holds exactly one pane, and the
                // badge is for tabs that hold more than one (A2/C27). Zero rather
                // than one only because the count is of a tab that does not exist
                // yet; both answers draw nothing, and zero is the honest one.
                pane_count: 0,
                // "Its own mark", in `showDropPreview`'s own words — the shell
                // this pane is running, not the shell its old tab was named
                // after. The ghost riding the pointer reads the very same
                // `pane_mark` (see [`Runtime::drag_label`]), and the two are one
                // picture of one pane: a stand-in wearing a different mark from
                // the ghost above it would be the strip and the pointer naming
                // two different shells for one drag.
                mark_kind: seats::pane_mark(
                    kind,
                    self.sessions.get(&seat).map(
                        |crate::TerminalPane { session: leaf, .. }| {
                            profiles::identity_mark(&leaf.launch_facts().profile)
                        },
                    ),
                    bt_render::chrome_palette(),
                )
                .0,
                ..seats::TabContent::default()
            },
        ))
    }

    /// **How many slots this window's tab list is holding for something that is
    /// not a tab** (缺陷 #189) — nought or one, and one exactly while
    /// [`Runtime::strip_stand_in`] is dressing a guest.
    ///
    /// Read off that function rather than off the drag, and that is the whole
    /// reason it exists: the stand-in has four ways not to be there — no drag
    /// and no visitor, a landing that is not [`DropLanding::StripExtract`], a
    /// source that is not a pane, a tab or a seat that has gone under the
    /// gesture — and a second reading of any of them is a scroller that reserves
    /// room for a card nobody drew, or draws a card the scroller cannot reach.
    /// The dressing costs one short string on the frames a drag is actually in
    /// flight and nothing at all on every other frame, because `strip_stand_in`
    /// returns at its first two lines when no hand is over this window.
    pub(crate) fn strip_guests(&self) -> usize {
        usize::from(self.strip_stand_in().is_some())
    }

    /// **Which surface this window is drawing its tab list on right now** —
    /// [`tab_surface`] asked of this window's posture.
    ///
    /// Of the *posture* and not of the stored preference, for
    /// [`Self::rail_posture`]'s own reason: a window in focus mode carries the
    /// `+` on the card column whatever `Tab layout` says.
    pub(in crate::runtime) fn tab_surface_now(&self) -> TabSurface {
        let posture = self.rail_posture();
        tab_surface(posture.draws_focus_rail(), posture.layout)
    }

    /// Point the "Tables" switch at `enabled` (2026-08-18).
    ///
    /// Presentation, so it is [`Self::apply_display_formulas`] exactly: every pane in every tab,
    /// an immediate write, and one frame's cost. Every session keeps the tables it has proven —
    /// the switch only decides whether a proven one is allowed to stand over its own pipe text —
    /// so turning it off shows the text again and turning it on brings the same blocks back with
    /// nothing re-scanned.
    pub(crate) fn apply_tables(&mut self, enabled: bool) -> Result<bool> {
        let mut settings = self.app.settings_store.loaded().clone();
        settings.tables = enabled;
        if !self.app.settings_store.store(settings) {
            return Ok(false);
        }
        for tab in &mut self.window.tabs {
            for (_, leaf) in tab.leaves_mut() {
                leaf.model_set_table_bands(enabled);
            }
        }
        self.publish_frame(FrameTrigger {
            occurred_at: Instant::now(),
            source: FrameSource::Expose,
        })?;
        Ok(true)
    }

    /// The stamp a table picture laid out now would carry.
    fn table_paint_stamp(&self, palette: &bt_render::ChromePalette) -> ([u8; 3], [u8; 3], [u8; 3]) {
        (
            palette.preview_grid_line,
            palette.preview_table_head_text,
            palette.files_row_hover,
        )
    }

    /// Make the renderer's table pictures agree with the tables actually on the glass.
    ///
    /// Three things at once, and they are one pass because they are one question — *which pictures
    /// does the next frame need, and are the ones we have still the right ones*: a table no frame
    /// shows any more is dropped, a table whose type size or palette has moved under it is laid
    /// out again, and a table nothing has drawn yet is laid out for the first time. The renderer is
    /// only told when something actually moved, so a window full of unchanged tables costs one map
    /// walk a frame and no allocation at all.
    ///
    /// **One picture per source per text size** (ticket 37): `sources` names each table with the
    /// size of the pane showing it, and a picture is laid out at that size.
    pub(in crate::runtime) fn refresh_table_paints(
        &mut self,
        sources: &[bt_render::TableBlockKey],
    ) {
        let palette = bt_render::chrome_palette();
        let stamp = self.table_paint_stamp(&palette);
        let mut changed = false;
        if self.window.table_paints.len() != sources.len()
            || sources
                .iter()
                .any(|source| !self.window.table_paints.contains_key(source))
        {
            self.window
                .table_paints
                .retain(|source, _| sources.contains(source));
            changed = true;
        }
        let stale: Vec<bt_render::TableBlockKey> = sources
            .iter()
            .filter(|source| {
                self.window
                    .table_paints
                    .get(*source)
                    .is_none_or(|held| held.stamp != stamp)
            })
            .cloned()
            .collect();
        for source in stale {
            let font_size_px = f32::from_bits(source.font_size_bits);
            let Some(block) = self.build_table_block(&source.source, font_size_px) else {
                continue;
            };
            self.window.table_paints.insert(
                source,
                TablePaint {
                    paint: block.paint,
                    stamp,
                },
            );
            changed = true;
        }
        if changed {
            let paints = self
                .window
                .table_paints
                .iter()
                .map(|(source, held)| (source.clone(), held.paint.clone()))
                .collect();
            self.window.renderer.set_table_blocks(paints);
        }
    }

    /// Every rendered table a set of frames is showing, by source **and by the size it is shown
    /// at** (ticket 37): each frame comes with the metrics it is drawn at, and two panes showing
    /// one source at two sizes name two pictures. `font_environment` is the device's
    /// [`bt_render::GpuContext::font_environment_epoch`].
    pub(in crate::runtime) fn table_sources<'a>(
        frames: impl Iterator<Item = (&'a bt_viewport::ViewportFrame, bt_render::CellMetrics)>,
        font_environment: u64,
    ) -> Vec<bt_render::TableBlockKey> {
        let mut sources: Vec<bt_render::TableBlockKey> = frames
            .flat_map(|(frame, metrics)| {
                frame
                    .math_blocks
                    .iter()
                    .map(move |placement| (placement, metrics))
            })
            .filter(|(placement, _)| {
                placement.artifact.kind == bt_viewport::RgbaArtifactKind::Table
                    && placement.display == bt_viewport::MathBlockDisplay::Rendered
            })
            .map(|(placement, metrics)| {
                bt_render::TableBlockKey::of(&placement.artifact.source, metrics, font_environment)
            })
            .collect();
        sources.sort();
        sources.dedup();
        sources
    }

    /// A proven table's "raster": its extent, and no pixels.
    ///
    /// The decoration pipeline asks a worker for a picture and gets back a size and some bytes;
    /// this answers the size half honestly and the bytes half with nothing, which is exactly what
    /// a table is — see [`bt_render::TableBlockPaint`]. The size is what the block reports as its
    /// artifact extent, so it is what decides how many transcript rows the block covers, and it is
    /// measured with the same shaper that will draw it.
    ///
    /// `font_size_px` is the asking pane's own face size (ticket 37): the extent decides how many
    /// of *that* pane's rows the block covers.
    pub(in crate::runtime) fn table_raster(
        &mut self,
        source: &str,
        font_size_px: f32,
    ) -> std::result::Result<MathRaster, MathRenderError> {
        let block = self
            .build_table_block(source, font_size_px)
            .ok_or(MathRenderError::NotDetected)?;
        Ok(MathRaster {
            rgba: Vec::new(),
            width_px: block.width_px,
            height_px: block.height_px,
            content_height_px: block.height_px,
            ascent_px: 0.0,
            descent_px: 0.0,
            baseline_px: 0.0,
            render_time: Duration::ZERO,
            inline_runs: Vec::new(),
        })
    }

    /// Ctrl+Tab / Ctrl+Shift+Tab, wrapping at both ends.
    pub(in crate::runtime) fn step_tab(&mut self, forward: bool) -> Result<()> {
        match stepped_tab(self.window.tabs.len(), self.window.active_tab, forward) {
            Some(index) => self.activate_tab(index, false),
            None => Ok(()),
        }
    }

    /// **How far each tab's chrome has changed hands this frame** — the ground,
    /// the ring, the title and the small marks of the tab that has just become
    /// the active one, and of the one that has just stopped being it
    /// ([`bt_render::TAB_ACTIVATION`]).
    ///
    /// **Keyed by [`TabId`] inside and by index outside**, and the translation
    /// happens here because this is the one place that can do it: a strip is a
    /// list of positions and a fade belongs to a *tab*, so a register keyed by
    /// index would hand the colour to whichever tab slid into the slot when one
    /// was closed. The index is resolved from the same `self.window.tabs` the
    /// chrome is about to be built from, on this frame, so the two cannot
    /// disagree.
    ///
    /// **A tab that has been closed mid-handover is forgotten rather than
    /// eased**: there is no row left on the glass for a fade home to be drawn
    /// on, which is `settle_git_pending`'s argument one surface along.
    pub(in crate::runtime) fn settled_tab_ink(&mut self, now: Instant) -> Vec<(usize, f32)> {
        let motion = self.app.motion;
        let active = self
            .window
            .tabs
            .get(self.window.active_tab)
            .map(|tab| tab.id);
        let places: BTreeMap<TabId, usize> = self
            .window
            .tabs
            .iter()
            .enumerate()
            .map(|(index, tab)| (tab.id, index))
            .collect();
        let mut wanted: Vec<TabId> = self
            .window
            .settling
            .held()
            .into_iter()
            .filter_map(|key| match key {
                Fading::TabActive(tab) => Some(tab),
                _ => None,
            })
            .collect();
        for gone in wanted
            .iter()
            .copied()
            .filter(|tab| !places.contains_key(tab))
            .collect::<Vec<_>>()
        {
            self.window.settling.forget(&Fading::TabActive(gone));
        }
        wanted.retain(|tab| places.contains_key(tab));
        if let Some(tab) = active
            && !wanted.contains(&tab)
        {
            wanted.push(tab);
        }
        wanted
            .into_iter()
            .map(|tab| {
                let ink = self.window.settling.settle(
                    &Fading::TabActive(tab),
                    0.0,
                    settling::Toward::eased(
                        f32::from(u8::from(active == Some(tab))),
                        bt_render::TAB_ACTIVATION,
                    ),
                    now,
                    motion,
                );
                (places[&tab], ink)
            })
            .collect()
    }

    /// What the tab under the menu can answer for, as of now.
    ///
    /// Read once, when the menu is raised, and carried in [`TabMenuState`] from
    /// then on — see [`TermMenuState`] for why a snapshot rather than a live
    /// read. It is sharper here than it is there: the strip *reorders itself*
    /// while a menu stands over it (a drag, a pin, a tab arriving from another
    /// window), and a row that changed its word or its greying under a
    /// descending hand would be this menu rewriting the sentence the reader is
    /// halfway through answering.
    fn tab_menu_subject(&self, tab: TabId) -> profiles::TabMenuSubject {
        let state = self.tab_state(tab);
        profiles::TabMenuSubject {
            pinned: state.is_some_and(|state| state.pinned),
            // **The same question `Duplicate tab` will ask when it runs**, asked
            // of the same map: a tab made of a folder or a file has no shell
            // behind it (§7.1.6h), so there is no profile and no working folder
            // for a copy to be seeded from. One door, so a greyed row and a
            // declined verb can never disagree about which tabs can be copied.
            can_duplicate: state.is_some_and(|state| state.focused().is_some()),
        }
    }

    /// Raise the menu a right press on a tab asked for.
    ///
    /// E61 first: the opener closes every other popup. **And nothing else** —
    /// in particular the tab is neither focused nor activated, which is the
    /// whole of what makes the menu's subject worth carrying. A right press is
    /// not a way of choosing a tab; it is a way of asking about one.
    ///
    /// A tab that is not in this window's strip raises nothing. The gesture
    /// cannot produce one today — the target came from a hit test over the strip
    /// this window is drawing — and it is refused here rather than trusted,
    /// because everything downstream is written against an id that may stop
    /// naming a tab at any moment and this is the one place that can say the
    /// menu never should have opened at all.
    pub(in crate::runtime) fn open_tab_menu_at(
        &mut self,
        tab: TabId,
        position: PhysicalPosition<f64>,
    ) -> Result<()> {
        if self.tab_slot_of(tab).is_none() {
            return Ok(());
        }
        self.close_popups_except(Popup::Tab);
        self.window.tab_menu = Some(TabMenuState {
            point: [position.x as f32, position.y as f32],
            tab,
            subject: self.tab_menu_subject(tab),
            hover: None,
            submenu_open: false,
            pointer_was: None,
            submenu_hold_until: None,
        });
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Where the tab menu is, if one is up.
    ///
    /// [`Runtime::term_menu_layout`]'s twin, anchored the same way: at the point
    /// the pointer was at, which no re-layout, no strip scroll and no reorder can
    /// move or destroy.
    pub(in crate::runtime) fn tab_menu_layout(&mut self) -> Option<profiles::TabMenuLayout> {
        let menu = self.window.tab_menu.as_ref()?;
        let (point, subject, submenu_open) = (menu.point, menu.subject, menu.submenu_open);
        let scale = self.window.renderer.scale_factor() as f32;
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        let windows = self.other_window_rows();
        let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
        let mut measure = |text: &str, size: f32| renderer.measure_chrome_text(gpu, text, size);
        Some(profiles::tab_menu_layout(
            point,
            (width as f32, height as f32),
            scale,
            subject,
            submenu_open,
            &windows,
            &mut measure,
        ))
    }

    /// The tab menu's own level of the overlay stack, or nothing when none is
    /// up.
    pub(in crate::runtime) fn tab_menu_layer(&mut self) -> MenuPaint {
        let Some(layout) = self.tab_menu_layout() else {
            return MenuPaint::none();
        };
        let Some(hover) = self.window.tab_menu.as_ref().map(|menu| menu.hover) else {
            return MenuPaint::none();
        };
        let travel = layout.travel();
        // The child's own direction, or the parent's for the frames where there
        // is no child to have one — an empty band reads neither.
        let child_travel = layout.submenu_travel().unwrap_or(Travel::Right);
        let windows = self.other_window_rows();
        let programs = &self.app.profile_programs;
        let (gpu, renderer) = (&mut self.app.gpu, &mut self.window.renderer);
        let mut measure = |text: &str, size: f32| renderer.measure_chrome_text(gpu, text, size);
        let mut layers = profiles::tab_menu_build(&layout, hover, &windows, programs, &mut measure);
        // `push_submenu`'s seam again: the menu on the first layer, the child on
        // the ones after it. Splitting there is what gives the two their own
        // clocks.
        let child = layers.split_off(1);
        MenuPaint {
            menu: layers,
            travel,
            child: Some((child, child_travel)),
        }
    }

    pub(in crate::runtime) fn close_tab_menu(&mut self) -> Result<bool> {
        if self.window.tab_menu.take().is_none() {
            return Ok(false);
        }
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// Open or shut this menu's window list, and report whether anything moved.
    ///
    /// [`Runtime::set_term_submenu`]'s twin on the third door, with that
    /// function's own guard against opening a child the parent has no heading
    /// for: with no other window there is no `Move to window ▸` row at all
    /// (`profiles::TabMenuRow::rows`), so a `→` that opened one anyway would hang
    /// a list off a row that is not on the glass.
    pub(in crate::runtime) fn set_tab_submenu(&mut self, open: bool) -> Result<bool> {
        let elsewhere = !self.other_window_ids().is_empty();
        let Some(menu) = self.window.tab_menu.as_mut() else {
            return Ok(false);
        };
        if menu.submenu_open == open || (open && !elsewhere) {
            return Ok(false);
        }
        menu.submenu_open = open;
        menu.submenu_hold_until = None;
        // The highlight follows the surface it is on: opening lands on the first
        // window, closing takes it back to the heading it came from, so `←`
        // leaves the keyboard somewhere rather than nowhere.
        menu.hover = Some(if open {
            profiles::TabMenuHover::Submenu(0)
        } else {
            profiles::TabMenuHover::Row(profiles::TabMenuRow::MoveToWindow)
        });
        // **The ring goes out with the list** (B9): a highlighted window with no
        // menu naming it is a window wearing a mark nobody can explain. Armed
        // again by the first hover inside the list that has just opened.
        self.aim_at_window(None);
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(true)
    }

    /// **The tab menu's hover, with the safety triangle in it** (#53) — the pane
    /// menu's own four steps, on the third door, and with B9's ring on top of
    /// them.
    pub(in crate::runtime) fn drive_tab_menu_hover(
        &mut self,
        position: PhysicalPosition<f64>,
    ) -> Result<bool> {
        let Some(layout) = self.tab_menu_layout() else {
            return Ok(false);
        };
        let hit = profiles::tab_menu_hit(&layout, position.x, position.y);
        let submenu = layout.submenu_frame();
        let to = [position.x as f32, position.y as f32];
        let now = Instant::now();
        let heading = profiles::TabMenuHit::Row(profiles::TabMenuRow::MoveToWindow);
        let Some(menu) = self.window.tab_menu.as_mut() else {
            return Ok(false);
        };
        // **On the child at all**, which is a question about its frame and not
        // about its rows — `profiles::TabMenuLayout::on_submenu` carries the
        // 2026-08-19 report that made it one. The heading keeps its place beside
        // it: a hand back on the row the child hangs from has not left the child
        // either.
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
        // The apex only moves when the triangle is not holding — a triangle
        // re-drawn from each intermediate position narrows to nothing and the
        // whole rule evaporates halfway across.
        if !held {
            menu.pointer_was = Some(to);
        }
        let hovered = match hit {
            Some(profiles::TabMenuHit::Row(row)) => Some(profiles::TabMenuHover::Row(row)),
            Some(profiles::TabMenuHit::Submenu(index)) => {
                Some(profiles::TabMenuHover::Submenu(index))
            }
            // The padding, the rule, a greyed row, and everywhere outside:
            // nothing is lit. A menu whose last-hovered row stayed lit while the
            // pointer sat in its own margin would be a menu Enter could fire from
            // a place that looks idle.
            Some(profiles::TabMenuHit::Surface) | None => None,
        };
        let mut changed = menu.submenu_open != was_open;
        if !held && menu.hover != hovered {
            menu.hover = hovered;
            changed = true;
        }
        // Resting on the heading opens the child, on the same 250ms every `⌄` in
        // the house takes. Armed here and matured in `advance_tab_menu`.
        if hit == Some(heading) && !menu.submenu_open {
            menu.submenu_hold_until
                .get_or_insert(now + profiles::CHEVRON_HOVER_OPEN_DELAY);
        }
        // **The ring is the hover, seen from the other window** (B9). Read off
        // the highlight rather than off the hit, so the keyboard's walk lights
        // the same window the pointer's would.
        let ring = match menu.hover {
            Some(profiles::TabMenuHover::Submenu(at)) => Some(at),
            _ => None,
        };
        let inside = hit.is_some();
        let aim = ring.and_then(|at| self.other_window_ids().get(at).copied());
        self.aim_at_window(aim);
        if changed && self.refresh_overlay() {
            self.present_chrome_change()?;
        }
        Ok(inside)
    }

    /// The tab menu's own clocks, matured — [`Runtime::advance_term_menu`]'s
    /// twin, and two clocks in one slot for its reason: a menu cannot be both
    /// waiting to open its child and holding it open against the rows.
    pub(in crate::runtime) fn advance_tab_menu(&mut self, now: Instant) -> Result<()> {
        let Some(menu) = self.window.tab_menu.as_mut() else {
            return Ok(());
        };
        let Some(due) = menu.submenu_hold_until else {
            return Ok(());
        };
        if now < due {
            return Ok(());
        }
        // **A matured hold is spent on the turn it comes due, whatever follows**
        // (T-WINDOW-THREAD-UNDER-LOAD). Left standing by a road below that cannot act — a rest
        // whose pointer has left the window, a heading that has no child to open — it was an
        // instant in the past that the wake fold handed `ControlFlow::WaitUntil` on every turn,
        // and the loop spun until the next pointer move. Whatever the roads below arm again
        // (the hover they drive) is a new hold of its own.
        menu.submenu_hold_until = None;
        if menu.submenu_open {
            // The cap ran out with the hand still short of the child. The
            // highlight is then owed to whatever the pointer is actually over,
            // which is asked of the geometry rather than remembered, because the
            // hold was deliberately keeping the answer stale.
            self.set_tab_submenu(false)?;
            if let Some(position) = self.window.pointer_position {
                self.drive_tab_menu_hover(position)?;
            }
            return Ok(());
        }
        self.set_tab_submenu(true)?;
        Ok(())
    }

    /// The tab menu's next wake-up, for the loop's set.
    pub(in crate::runtime) fn tab_menu_deadline(&self) -> Option<Instant> {
        self.window.tab_menu.as_ref()?.submenu_hold_until
    }

    /// Do what one entry of the tab menu says, and put the menu away.
    ///
    /// The menu closes *first*, on [`Runtime::run_pane_menu_row`]'s order and
    /// for a sharper version of its reason: one of these verbs opens a text
    /// editor over the very tab the menu is standing on, two of them take the
    /// tab out of this window, and one destroys it.
    ///
    /// **The subject is an id and it is resolved here**, at the instant the verb
    /// runs — never at the instant the menu opened. Between the press that raised
    /// this and the one that ran it the strip can have been dragged into a new
    /// order, re-partitioned by a pin, or joined by a tab from another window; an
    /// index taken at raise time would by then name whatever had slid into that
    /// slot. A tab that has gone in the meantime is not a fault: nothing happens,
    /// which is the same answer `run_pane_verb` gives for a seat whose shell has
    /// exited.
    pub(in crate::runtime) fn run_tab_menu_row(&mut self, hit: profiles::TabMenuHit) -> Result<()> {
        // The menu's own padding, the rule, a greyed row. A press there is the
        // menu swallowing it — decided in `mouse_input` — so there is nothing to
        // spend and, in particular, no menu to take away.
        if hit == profiles::TabMenuHit::Surface {
            return Ok(());
        }
        // **The child's row is resolved while the child still exists** (B9): a
        // `Submenu` hit counts rows on the glass, and what those rows are about
        // is a fact about the layout — which is built out of the menu state the
        // take below removes. Resolved *before* the take for the second half of
        // the same reason, so `other_window_ids` reads the same directory the
        // list was drawn from.
        let bound_for = match hit {
            profiles::TabMenuHit::Submenu(at) => {
                let of = self
                    .tab_menu_layout()
                    .and_then(|layout| layout.submenu_row(at));
                match of {
                    Some(of) => Some(self.other_window_ids().get(of).copied()),
                    // A press on a child that is no longer there — the ordinary
                    // case rather than a fault.
                    None => return Ok(()),
                }
            }
            _ => None,
        };
        let Some(menu) = self.window.tab_menu.take() else {
            return Ok(());
        };
        let tab = menu.tab;
        // **The ring goes with the menu**, wherever the press lands: a window
        // still wearing the mark after the list that put it there has gone is a
        // window claiming to be a destination nobody is choosing.
        self.aim_at_window(None);
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        if let Some(window) = bound_for {
            let Some(window) = window else {
                return Ok(());
            };
            return self.move_tab_to_window(tab, window);
        }
        match hit {
            profiles::TabMenuHit::Row(row) => match row {
                // The same editor a double click on the tab body opens, through
                // the same door — §7.1.6e's rule, and the reason this row is
                // owed at all: a double click is not something a list can tell
                // you about.
                profiles::TabMenuRow::Rename => self.open_rename(tab),
                // Both faces of the one row run the one verb: `toggle_pin` is
                // the `.pin` button's own door, so the row and the button can
                // never disagree about what pinning does or about where the
                // strip's partition is enforced.
                profiles::TabMenuRow::Pin => {
                    let Some(index) = self.tab_slot_of(tab) else {
                        return Ok(());
                    };
                    self.toggle_pin(index)
                }
                profiles::TabMenuRow::Duplicate => self.duplicate_tab(tab),
                profiles::TabMenuRow::MoveToNewWindow => self.move_tab_to_new_window(tab),
                // The heading is not a verb: pressing it opens the window list,
                // and that press never reaches here. Listed so the match is
                // exhaustive over a closed set rather than over a wildcard that
                // would silently swallow a row added later.
                profiles::TabMenuRow::MoveToWindow => Ok(()),
                // The `×`'s own verb, reached through the `×`'s own door — so
                // the dirty gate a destruction has to pass is passed once and
                // not twice.
                profiles::TabMenuRow::Close => {
                    let Some(index) = self.tab_slot_of(tab) else {
                        return Ok(());
                    };
                    self.close_tab(index)
                }
            },
            // Both already answered above.
            profiles::TabMenuHit::Submenu(_) | profiles::TabMenuHit::Surface => Ok(()),
        }
    }

    /// **`Duplicate tab`** — a tab seeded from *this* tab's own active pane.
    ///
    /// The profile and the folder come off one leaf and that leaf is **this
    /// tab's**, not the focused window's: a tab menu is very often raised on a
    /// tab that is not on screen (a right press does not activate anything), and
    /// a duplicate seeded from whatever happened to be in front would be a copy
    /// of a different tab wearing this one's row. `TabState` carries its own
    /// `sessions` and its own `focused_leaf`, so a background tab's active pane
    /// is reachable without activating it, and [`TabState::focused`] is the one
    /// reader that pairs them.
    ///
    /// **A tab with no shell is refused here as well as greyed there.** The row
    /// is drawn unavailable (`profiles::TabMenuSubject::can_duplicate`) and the
    /// hit test refuses it, so this early return is unreachable through the menu;
    /// it is stated anyway, because the guard in the geometry is about a
    /// *snapshot* and the tab can have lost its shell since — and "duplicate a
    /// tab that has nothing to duplicate" has no honest answer, only arbitrary
    /// ones.
    ///
    /// It goes through [`Self::new_tab_seeded_from`] rather than through anything
    /// of its own, which is what keeps `Duplicate tab` and every other door onto
    /// a new tab one implementation.
    fn duplicate_tab(&mut self, tab: TabId) -> Result<()> {
        let Some(state) = self.tab_state(tab) else {
            return Ok(());
        };
        let Some(leaf) = state.focused_pane() else {
            return Ok(());
        };
        // The pane's own profile: the shell it was, for a pane whose agent was resumed in it (row
        // 195).
        let profile = leaf.own_profile(&self.app.session_registry).to_owned();
        // Where the pane stands, the one `Restart shell` reads: its report, else its shell
        // process's folder (T-CWD-FROM-PROCESS), else the folder it was put down in.
        let cwd = leaf.session.seed_place_for_a_new_shell();
        // The source profile *is* the target profile, so `cwd_for_spawn` has no
        // namespace to cross and the folder arrives exactly as the shell reported
        // it. That is the sentence this row promises — the same shell, in the
        // same place — said in the one function that knows how to say it.
        // A duplicate of a tab a launch carried an environment into carries it too: it is the
        // tab's (coordinator's ruling 2026-10-09).
        let environment = state.carried_environment.clone();
        self.new_tab_seeded_from(&profile, None, &profile, cwd, environment)
    }

    /// **`Move tab to new window`** — the row 丙2 exists for.
    ///
    /// The tear-out onto the desktop and this row are one verb behind two doors,
    /// and until this menu the drag was the *only* door: a tab dragged past this
    /// window's glass becomes a window of its own, with no landing box, no
    /// visible ghost and no cursor change to say so. The audit's own prescription
    /// was a menu row with the same name, and this is it.
    ///
    /// **It is [`Runtime::move_pane_to_new_window`] with the first half deleted.**
    /// That verb promotes a pane to a tab and then hands the tab over; a tab is
    /// already a tab, so there is nothing to promote — which is also why the
    /// errand's `promoted` is `false` rather than a flag this row has to
    /// remember: nothing was made here that a refusal would have to report.
    ///
    /// **The window has to exist before the tab can move into it**, and only the
    /// loop's own door may create one, so the errand is written down here and
    /// spent in [`FolioApp::open_pending_window`] — in the same turn, before any
    /// frame is drawn. [`App::pending_new_windows`]'s standing shape and its
    /// standing reason.
    fn move_tab_to_new_window(&mut self, tab: TabId) -> Result<()> {
        if self.tab_slot_of(tab).is_none() {
            return Ok(());
        }
        let errand = TearOut {
            tab,
            from: self.window_id(),
            promoted: false,
            // A menu row names no place — see [`TearOut::at`]. The window opens
            // where every other new window opens, because a reader who pressed a
            // *verb* pointed at a verb and not at a rectangle.
            at: None,
        };
        let like = self.window_id();
        self.app
            .pending_new_windows
            .push(NewWindowPlan::receiving(like, errand));
        Ok(())
    }

    /// **Move this tab into a window that is already open** — the third exit's
    /// submenu, and [`Runtime::move_pane_to_window`] with the promotion dropped.
    ///
    /// It writes the *drag's* errand rather than reaching for the transfer
    /// itself, which is that function's own ruling and the reason it holds here
    /// too: only [`FolioApp`] can see two windows at once, a menu row arrives at
    /// one `Runtime` that can see neither, and `settle_drag_handover` is where
    /// the transfer, the refusal card and the landing already live. A
    /// [`DragSource::Tab`] is exactly what that road takes for cargo that is
    /// already a tab.
    ///
    /// The landing is the end of the target's strip. A drag lands where the hand
    /// let go and this row has no hand over that window at all — so the honest
    /// answer is the one every append in this program gives.
    fn move_tab_to_window(&mut self, tab: TabId, window: WindowId) -> Result<()> {
        if window == self.window_id() || self.tab_slot_of(tab).is_none() {
            return Ok(());
        }
        let slot = self
            .app
            .windows_open
            .iter()
            .find(|open| open.id == window)
            .map_or(0, |open| open.tabs);
        self.app.pending_handover = Some(DragHandover {
            cargo: DragSource::Tab(tab),
            from: self.window_id(),
            into: HandoverInto::Window {
                window,
                landing: DropLanding::StripExtract { slot },
            },
        });
        Ok(())
    }

    /// One key, with the tab menu holding the keyboard.
    ///
    /// [`Runtime::term_menu_key`]'s four rules verbatim — Esc unwinds one layer,
    /// the arrows walk, Enter/Space run, everything else is swallowed — because
    /// §7.1.3's 「可键盘化」 is a promise about context menus rather than about
    /// any particular one, and a menu that could not be walked would be the one
    /// list in this window reachable only by a pointer. Which would be a poor
    /// joke on a menu that exists because a *gesture* was unreachable.
    pub(in crate::runtime) fn tab_menu_key(&mut self, event: &Keystroke) -> Result<()> {
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                // One press, one layer — §7.1.5's ladder read inside a single
                // popup. A key that closed both would make the child unclosable
                // without also losing the parent.
                if !event.repeat && !self.set_tab_submenu(false)? {
                    self.close_tab_menu()?;
                }
            }
            Key::Named(NamedKey::ArrowRight)
                if matches!(
                    self.window.tab_menu.as_ref().and_then(|menu| menu.hover),
                    Some(profiles::TabMenuHover::Row(row)) if row.has_submenu()
                ) =>
            {
                self.set_tab_submenu(true)?;
            }
            Key::Named(NamedKey::ArrowLeft)
                if matches!(
                    self.window.tab_menu.as_ref().and_then(|menu| menu.hover),
                    Some(profiles::TabMenuHover::Submenu(_))
                ) =>
            {
                self.set_tab_submenu(false)?;
            }
            // Repeats on the travel keys and nowhere else: holding an arrow down
            // is one continuous "further", and holding Enter is not one
            // continuous "again".
            //
            // **The walk stays on the parent while the child is up**, which is
            // the terminal menu's own arrangement: the window list is a pointer
            // surface with an `←` out of it, and that is the same promise this
            // menu's other rows keep.
            Key::Named(NamedKey::ArrowDown) | Key::Named(NamedKey::ArrowUp) => {
                let forwards = matches!(event.logical_key, Key::Named(NamedKey::ArrowDown));
                // **The rows this menu is showing**, read off the picture rather
                // than off the enum (the ruling of 2026-08-25), so the walk
                // cannot stop on a `Move to window ▸` this session has no second
                // window for — nor on a `Duplicate tab` greyed on a folder tab.
                let shown: Vec<profiles::TabMenuItem> = self
                    .tab_menu_layout()
                    .map(|layout| layout.items().to_vec())
                    .unwrap_or_default();
                if let Some(menu) = self.window.tab_menu.as_mut() {
                    let current = match menu.hover {
                        Some(profiles::TabMenuHover::Row(row)) => Some(row),
                        Some(profiles::TabMenuHover::Submenu(_)) | None => None,
                    };
                    menu.hover = profiles::tab_menu_step(current, forwards, &shown)
                        .map(profiles::TabMenuHover::Row);
                }
                if self.refresh_overlay() {
                    self.present_chrome_change()?;
                }
            }
            Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Space) => {
                if !event.repeat
                    && let Some(hover) = self.window.tab_menu.as_ref().and_then(|menu| menu.hover)
                {
                    match hover {
                        // The heading opens its child rather than running, which
                        // is what `→` does and what a click does.
                        profiles::TabMenuHover::Row(row) if row.has_submenu() => {
                            self.set_tab_submenu(true)?;
                        }
                        profiles::TabMenuHover::Row(row) => {
                            self.run_tab_menu_row(profiles::TabMenuHit::Row(row))?;
                        }
                        profiles::TabMenuHover::Submenu(index) => {
                            self.run_tab_menu_row(profiles::TabMenuHit::Submenu(index))?;
                        }
                    }
                }
            }
            // Everything else is swallowed rather than passed down. With a menu
            // on screen there is nothing to type into.
            _ => {}
        }
        Ok(())
    }

    /// **`New terminal in folder…`, from the new-tab menu** — ask the system for
    /// a folder and open a tab there (user ruling 2026-08-20).
    ///
    /// [`Runtime::browse_for_split_root`]'s sibling and its whole difference is
    /// the container: that row gives the pane you are in a neighbour, this one
    /// gives the window a tab. Both queue rather than show, for the reason
    /// written out at length on [`Runtime::browse_for_root`] — `IFileDialog::Show`
    /// runs a nested message loop under the `&mut` borrow that started it.
    ///
    /// **The menu is already gone**: the picker's press router closes it before
    /// it dispatches any row, which is §7.1.6e's requirement and not something
    /// this verb has to remember. A popup left standing behind a system modal is
    /// a popup nothing can dismiss.
    ///
    /// Where the chooser opens is the same courtesy every other door shows: the
    /// folder the pane you are looking at is standing in (`ShellSession::folder`:
    /// its last OSC 7 report, else its shell process's folder, else the folder it
    /// was opened in), and failing
    /// that the place a tab of the default profile would have started in anyway.
    /// The second half is asked of the profile rather than of this process,
    /// because "wherever Folio happens to be running from" is
    /// `C:\WINDOWS\system32` for an installed shortcut, which is not a place
    /// anybody meant.
    pub(in crate::runtime) fn browse_for_new_tab_root(&mut self) {
        let start = self
            .focused()
            .and_then(|leaf| {
                leaf.folder(&crate::pane_folder::SystemProcessFolders)
                    .into_folder()
            })
            .or_else(|| {
                // `working_directory` and not the whole place: this is a Windows
                // dialog, and that field is by construction the half of a
                // `SpawnPlace` a Windows process can be handed. A profile that
                // names its home to a launcher instead has no Windows spelling
                // for it, and `None` there is the honest answer rather than a
                // path the chooser would reject.
                profiles::spawn_place(
                    profiles::index_of_id(&self.default_profile_id()),
                    None,
                    &bt_pty::SystemShellEnvironment,
                )
                .place
                .working_directory
            });
        match self.window.folder_picker.request(start.as_deref()) {
            Ok(true) => self.window.folder_pick = Some(FolderPick::NewTabIn),
            // Already queued or already open: a second request while one is up is
            // one dialog, not two, and whoever asked first keeps the answer.
            Ok(false) => {}
            Err(error) => crate::diagnostics::stderr_line(format!(
                "recoverable folder chooser failure: {error}"
            )),
        }
    }

    /// **`Move pane to new tab`** — the pane leaves this tab and becomes the
    /// only pane of one of its own.
    ///
    /// **The leaf moves; it is not respawned.** This is the same verb, through
    /// the same function, that dropping a pane on the tab strip already runs
    /// (N157/K123) — [`tear_pane_into_tab`] takes the `Seat` out of the tree and
    /// carries the session across under its new id, so the shell keeps its
    /// scrollback, its child processes and its working directory. Two gestures
    /// that look the same on screen and differ in whether the user's work
    /// survives are not interchangeable, and a menu row that quietly killed a
    /// shell and started a fresh one in a new tab would be exactly that.
    ///
    /// The new tab lands at the end of the strip rather than beside the one it
    /// came from, and is **not activated** — N157's rule, and it is the right one
    /// here for the same reason it is right for the drag: the gesture was "put
    /// this over there", not "take me there".
    ///
    /// **§7.1.6k left this row alone, and the ruling says so in as many words**
    /// (*"「Move pane to new tab」两步路保留"*). The spring-loaded drop is a
    /// second door onto *moving a pane*, not a replacement for the menu's — a
    /// hand that would rather point twice than carry something across the window
    /// keeps the way it already knows, and the two never disagree because the row
    /// and the drag call one verb.
    pub(in crate::runtime) fn move_pane_to_new_tab(&mut self, seat: SeatId) -> Result<()> {
        let slot = self.window.tabs.len();
        let leaf = LeafId {
            tab: self.window.tabs[self.window.active_tab].id,
            seat,
        };
        // The id the tear-out hands back belongs to the row below this one,
        // which has a second half to give it to. This row's whole story is that
        // the pane is a tab now, and a lone pane's `None` is §7.1.6i's recorded
        // no-op rather than a failure.
        let _ = self.extract_pane_into_new_tab(leaf, slot)?;
        Ok(())
    }

    /// The tabs whose own triggers opened the floats on screen — `.vtab.shown`'s
    /// rows (Q173), as positions in the strip.
    ///
    /// A **list** since 2026-08-12, for the plain reason that there can now be
    /// several windows and each of them came from somewhere: with one slot, two
    /// pinned trees from two tabs would have left one of those rows dark while
    /// the window it belongs to was still on screen, which is the very thing
    /// Q173 exists to prevent.
    ///
    /// A float torn out of a *pane* head or popped out of a column contributes
    /// nothing: neither has a tab-level trigger, so there is no row entitled to
    /// say "this one is mine".
    pub(in crate::runtime) fn float_shown_tabs(&self) -> Vec<usize> {
        let mut rows: Vec<usize> = self
            .window
            .float
            .live_windows()
            .filter_map(|win| match win.origin? {
                float::FloatTrigger::Tab(id) => {
                    self.window.tabs.iter().position(|tab| tab.id == id)
                }
                float::FloatTrigger::Pane(_) | float::FloatTrigger::Reference { .. } => None,
            })
            .collect();
        rows.sort_unstable();
        rows.dedup();
        rows
    }

    /// **The earliest settle any pane the reader can see still owes.**
    ///
    /// Every leaf of the tab on screen, for the reason the synchronized-update
    /// deadline walks every leaf: a stability window is a property of one pane's
    /// rows, and the pane that has just printed a `$$…$$` block is very often not
    /// the pane holding the keyboard. Read through the tab's `Deref` this asked
    /// the focused leaf alone, so a sibling that printed a block and then went
    /// quiet had nothing to wake the loop on its behalf.
    ///
    /// Only the tab on screen, because the artifacts this settles are scheduled
    /// off a frame and a tab nobody is looking at makes none; switching to it
    /// projects it and asks the whole question again.
    ///
    /// A tab with no shell has no live output to stabilise and answers `None`,
    /// which is the no-op §7.1.6h asks for.
    pub(in crate::runtime) fn live_stability_deadline(&self) -> Option<Instant> {
        self.window.tabs[self.window.active_tab]
            .leaves()
            .filter_map(|(_, leaf)| bt_compose::deadlines(leaf.terminal_model()).live_stability)
            .min()
    }

    /// What every tab hangs off its trailing end, in strip order.
    ///
    /// The clock is read once, here, so the whole strip lays out against a single
    /// instant — sampling per tab would let two tabs in the same frame disagree
    /// about what time it is, and a reveal is a function of time.
    pub(crate) fn tab_trailers(&self, now: Instant) -> Vec<seats::TabTrailer> {
        let motion = self.app.motion;
        let audible = self.audible_tabs();
        // **F57 asked at the one place both axes read the run.** The strip and
        // the rail are two drawings of `self.tabs` and both are built from here,
        // so a partition broken by any write path — including one written after
        // this line — is caught on the first frame that tries to draw it, naming
        // F57 instead of arriving as a screenshot nobody can explain. This is the
        // sentence `pins_are_normalized` was written to be held to, and it is a
        // question rather than a repair: the fixing belongs to
        // [`settle_pin_partition`] at the write, and a read that quietly sorted
        // would hide the very path that needs finding.
        debug_assert!(
            seed::pins_are_normalized(&self.window.tabs, |tab| tab.pinned),
            "F57: the pinned run leads the strip"
        );
        self.window
            .tabs
            .iter()
            .map(|tab| seats::TabTrailer {
                pinned: tab.pinned,
                reveal: tab.pin_reveal.sample(now, motion).0,
                // H107, asked of the tree and not of a cached flag: "exactly one
                // pane, and it is a terminal" is a fact about the layout, and the
                // layout is the only thing entitled to answer it.
                files: tab.seats.is_lone_terminal(),
                files_lit: tab.files_lit.sample(now, motion).0,
                audible: audible.contains(&tab.id),
            })
            .collect()
    }

    /// **Which tabs of this window have a page making a sound** (user ruling
    /// 2026-08-27; `docs/DESIGN.md` §7.23 ⑩).
    ///
    /// Built once per strip rather than asked per tab, because `window.web` is
    /// keyed by leaf and a per-tab question would walk the whole map once for
    /// every tab — and because the two strips are two drawings of one answer,
    /// exactly as [`Self::tab_trailers`] is one builder for both.
    ///
    /// **Any page is enough.** A tab is a container, the mark says the sound is
    /// inside it, and one page is as much inside it as two.
    pub(in crate::runtime) fn audible_tabs(&self) -> std::collections::BTreeSet<TabId> {
        let mut tabs: std::collections::BTreeSet<TabId> = self
            .window
            .web
            .iter()
            .filter(|(_, web)| web.playing_audio())
            .map(|(leaf, _)| leaf.tab)
            .collect();
        // **And the recordings, which are where a sound comes from now** (route
        // B slice ②, 2026-08-28; §7.44 ②, closing §7.42 ⑪ ⓓ).
        //
        // The line above asked a browser `IsDocumentPlayingAudio` — a question
        // about a *document*, answered by an engine, arriving as an event this
        // window had to subscribe to and remember. The new judgement is the
        // ruling's own and needs no memory: `playing && !muted`, read off the
        // engine at the instant the strip is drawn, plus `has_audio` so that a
        // silent screen capture does not point a reader at a tab with nothing to
        // hear. See `video_seat::VideoSeat::is_sounding`.
        //
        // **A float's and a card's recording belong to no tab**, and neither is
        // in this set: the mark says *which tab* the sound is in, and a floating
        // window is not in one. That is not a gap — a float is on the glass in
        // front of the reader, which is the thing the mark exists to help them
        // find.
        tabs.extend(
            self.window
                .video
                .iter()
                .filter(|(_, seat)| seat.is_sounding())
                .filter_map(|(surface, _)| match surface {
                    PreviewSurface::Seat(leaf) => Some(leaf.tab),
                    PreviewSurface::Float(_) | PreviewSurface::Peek => None,
                }),
        );
        tabs
    }

    /// Which tab the pointer is on. Every trailing control belongs to its tab,
    /// so hovering the `×` or the pin is still hovering the tab — the mock-up's
    /// `.tab:hover .pin` is a descendant rule and holds the pin open while the
    /// pointer is anywhere inside.
    pub(crate) fn hovered_tab(&self) -> Option<usize> {
        match self.window.seat_pointer.hover {
            // The folder is a control *of* its tab, so hovering it is hovering
            // the tab — the mock-up's `.tab:hover .tab-files` is a descendant
            // rule, and a trigger that stopped counting as its own tab's hover
            // would go dark the instant the pointer reached it.
            Some(
                seats::ChromeTarget::Tab(index)
                | seats::ChromeTarget::TabClose(index)
                | seats::ChromeTarget::TabPin(index)
                | seats::ChromeTarget::TabFiles(index),
            ) => Some(index),
            _ => None,
        }
    }

    /// Repaint the chrome when the pointer moves onto or off a divider, a close
    /// affordance or a collapsed bar.
    /// **The tab list, on whichever axis this window is wearing it** — the
    /// strip, the icon rail, or the focus column, asked as one surface.
    ///
    /// Lifted out of [`Self::chrome_target_at`] so that a second caller can ask
    /// the very same question: [`Self::web_page_at`] has to subtract it, and a
    /// subtraction written a second time there would be a second answer to
    /// "where is the tab list" for the two to drift apart on. It is the head of
    /// the chrome ladder and nothing else moved.
    ///
    /// **Total over its own rectangle and `None` everywhere else** — all three
    /// hit tests promise that (`hit_focus_rail`, `hit_rail_chrome`,
    /// `hit_tab_chrome` each answer `None` before they answer anything), which
    /// is what makes `is_some()` a usable reading of "the list covers this
    /// pixel".
    pub(in crate::runtime) fn tab_list_target_at(
        &self,
        position: PhysicalPosition<f64>,
    ) -> Option<seats::ChromeTarget> {
        let scale = self.window.renderer.scale_factor() as f32;
        let (width, height) = self.window.renderer.presentation_geometry().swapchain_size;
        let (width, height) = (width as f32, height as f32);
        let now = Instant::now();
        let (trailers, pinned) = self.rail_list(now);
        let rail = self.sampled_rail(now);
        // **R1 — the tab list answers first, on whichever axis it is on.**
        //
        // The two are exclusive by construction and not by luck: `hit_rail_chrome`
        // returns `None` for a horizontal layout and `tab_strip_geometry` draws
        // nothing in a vertical one, so this is one list asked in one place rather
        // than two lists racing. It answers *before* `hit_chrome` because an open
        // icon rail lies over the panes (Q179) — asking the panes first would hand
        // every click on an open rail to whatever is underneath it.
        //
        // Both branches hand back the same `ChromeTarget::Tab/TabClose/TabPin`,
        // so every click handler downstream — activation, the middle-click close,
        // the press that becomes a drag — is untouched by the axis.
        //
        // **Focus mode is a third branch of the same one place** (§7.1.6b′): the
        // card column is the tab list while it is up, and it answers the very
        // same `Tab`/`TabClose` targets — which is what makes "clicking a card is
        // clicking that tab" true without a second handler anywhere below here.
        match if rail.draws_focus_rail() {
            None
        } else {
            Some(rail.layout)
        } {
            None => seats::hit_focus_rail(
                height,
                scale,
                self.platform_chrome(),
                &trailers,
                self.strip_guests(),
                self.window.rail_scroll,
                rail,
                position.x,
                position.y,
            ),
            Some(seats::TabLayoutMode::Vertical) => seats::hit_rail_chrome(
                height,
                scale,
                self.platform_chrome(),
                &trailers,
                pinned,
                self.window.rail_scroll,
                rail,
                position.x,
                position.y,
            ),
            Some(seats::TabLayoutMode::Horizontal) => seats::hit_tab_chrome(
                width,
                scale,
                self.platform_chrome(),
                &trailers,
                self.window.active_tab,
                self.window.tab_scroll,
                position.x,
                position.y,
            ),
        }
    }

    /// A left press on a tab's body (J105, and the first half of J99).
    ///
    /// It arms the promise and nothing else — no view changes here, which is the
    /// whole mechanism. The second press of a double click arms nothing either:
    /// the first one already put the view on this tab, so there is nothing left
    /// for it to owe.
    pub(in crate::runtime) fn press_tab(
        &mut self,
        index: usize,
        position: PhysicalPosition<f64>,
    ) -> Result<()> {
        let now = Instant::now();
        let tab = self.window.tabs[index].id;
        // Deliberately *not* counted here. A click is complete when the button
        // comes back up, which is why `dblclick` is a release-time event;
        // counting the press as well would pair each click with itself and turn
        // the very first one into a double.
        // One button, one press: whichever source the router chose, the others
        // are not being held.
        self.drop_pane_press();
        self.drop_row_press();
        self.latch_tab_press(if index == self.window.active_tab {
            TabPress::settled(tab, position, now)
        } else {
            TabPress::armed(tab, position, now)
        });
        Ok(())
    }

    /// The left button coming back up over `target`.
    pub(in crate::runtime) fn release_tab_press(
        &mut self,
        mut press: TabPress,
        target: Option<seats::ChromeTarget>,
    ) -> Result<()> {
        let over = match target {
            Some(seats::ChromeTarget::Tab(index)) => self.window.tabs.get(index).map(|tab| tab.id),
            _ => None,
        };
        if press.released_over(over) {
            self.activate_tab(self.tab_index(press.tab), false)?;
        }
        // The editor opens on the *second* release, which is where `dblclick`
        // fires: down, up, click, down, up, click, and only then `dblclick`
        // (mock-up 5737). The first click has already activated the tab by the
        // time this runs a second time, which is why the editor never has to
        // activate anything itself.
        let Some(clicked) = over.filter(|tab| *tab == press.tab) else {
            // Down here and up there is not a click on either, and it is not the
            // first half of one either.
            self.window.tab_clicks.interrupt();
            return Ok(());
        };
        if self.window.tab_clicks.register(clicked, Instant::now()) == TabClick::Double {
            self.open_rename(clicked)?;
        }
        Ok(())
    }

    /// The strip's live geometry — the slots every drag judgement is made
    /// against.
    fn strip_geometry(&self, now: Instant) -> seats::TabStripGeometry {
        let scale = self.window.renderer.scale_factor() as f32;
        let (width, _) = self.window.renderer.presentation_geometry().swapchain_size;
        seats::tab_strip_geometry(
            width as f32,
            scale,
            self.platform_chrome(),
            &self.tab_trailers(now),
            self.window.active_tab,
            self.window.tab_scroll,
        )
    }

    /// **The tab run the drag is happening in, whichever axis it is on** (R3).
    ///
    /// The one place the layout mode is read by the drag engine. Everything
    /// downstream of this — the grip, the carry, the reorder, the tear-out's
    /// caret, the FLIP deltas — takes a [`seats::TabRun`] and cannot tell which
    /// surface it got, which is the whole point: the mock-up's `stripEl()`
    /// (6505) is one function for the same reason.
    ///
    /// **`None` is a real answer.** A collapsed rail puts no tab list on screen,
    /// and with no list there is nothing to drag along and nothing for a torn-out
    /// pane to be dropped into — so every caller's "there is no run" branch is
    /// the honest behaviour rather than a failure to handle. The horizontal strip
    /// has no such state: it is always drawn, even holding one tab.
    pub(crate) fn tab_run(&self, now: Instant) -> Option<seats::TabRun> {
        // **In focus mode the panel holds a card column, and the column is a
        // tab run like the other two** (§7.1.6b′ ④, 2026-08-20). It offers a card
        // every slot the list has, and since the user's ruling of 2026-08-29 it
        // offers a pane both of the things the other two runs offer one — the
        // hand-over onto a card, and the tear-out into the blank. The one drag
        // it still turns away is a file row (③), and it turns that away through
        // the run rather than beside it, so this branch stays a choice of
        // surface and never becomes a second set of drag rules. `None` here
        // would be the one wrong answer: it would hand every drop over the
        // column to the pane behind it.
        if self.window.focus_mode {
            return self
                .focus_rail_geometry_now(now)
                .as_ref()
                .map(seats::focus_rail_run);
        }
        match self.window.rail.layout {
            seats::TabLayoutMode::Horizontal => {
                let scale = self.window.renderer.scale_factor() as f32;
                Some(seats::strip_run(&self.strip_geometry(now), scale))
            }
            seats::TabLayoutMode::Vertical => {
                self.rail_geometry_now(now).as_ref().map(seats::rail_run)
            }
        }
    }

    /// **Which of this window's two scroll offsets the run in
    /// [`Runtime::tab_run`] was solved at** (缺陷 #188).
    ///
    /// The card column and the vertical rail share `rail_scroll` because they
    /// share the panel — the same sentence [`Runtime::scroll_rail`] is built on
    /// — and the horizontal strip has `tab_scroll` of its own. This pair mirrors
    /// [`Runtime::tab_run`]'s branch and must go on mirroring it: reading the
    /// offset off one surface while the run came from another would auto-scroll
    /// a list nobody is pointing at.
    ///
    /// It is a pair and not a `&mut f32` so that the write stays a write to a
    /// named field on the window rather than a borrow handed out of this
    /// function, which is what lets the caller re-survey the drag in the same
    /// breath.
    pub(in crate::runtime) fn tab_run_scroll(&self) -> f32 {
        if self.window.focus_mode || self.window.rail.layout == seats::TabLayoutMode::Vertical {
            self.window.rail_scroll
        } else {
            self.window.tab_scroll
        }
    }

    /// [`Runtime::tab_run_scroll`]'s other half — put the run's list where the
    /// auto-scroll says it now stands.
    pub(in crate::runtime) fn set_tab_run_scroll(&mut self, scroll: f32) {
        if self.window.focus_mode || self.window.rail.layout == seats::TabLayoutMode::Vertical {
            self.window.rail_scroll = scroll;
        } else {
            self.window.tab_scroll = scroll;
        }
    }

    /// K111 and J106 — the press has travelled 6px, so it is a drag now.
    ///
    /// The activation is not a side effect: "reordering IS commitment to the
    /// strip context: the tab in hand shows itself, whether or not the press
    /// timer had fired" (mock-up 6832-6833). Committing it here is also what
    /// pays the press's promise for good, so a drag that is later cancelled has
    /// nothing left to owe (J108).
    ///
    /// The grip is measured from the press's own origin rather than from the
    /// pointer's position now. That is what `startDrag` does (6484-6486) and it
    /// is the difference between a tab that stays where your fingers put it and
    /// one that snaps 6px sideways the instant it comes free.
    pub(in crate::runtime) fn begin_tab_drag(
        &mut self,
        press: TabPress,
        position: PhysicalPosition<f64>,
    ) -> Result<()> {
        let Some(index) = self.window.tabs.iter().position(|tab| tab.id == press.tab) else {
            return Ok(());
        };
        // N163's `homeWs`, read before the activation below can change the
        // answer: this is the tab whose layout the user was looking at when the
        // gesture started, and the one they mean when they aim below the strip.
        let home = self.window.tabs[self.window.active_tab].id;
        self.activate_tab(index, false)?;
        // Re-read the run: activating may have scrolled it to reveal the tab,
        // and a grip measured against the old scroll would be wrong by exactly
        // that much.
        let index = self.tab_index(press.tab);
        let now = Instant::now();
        let Some(grab) = self.tab_run(now).and_then(|run| {
            run.start(index)
                .map(|start| run.pos(press.latch.origin.x, press.latch.origin.y) - start)
        }) else {
            return Ok(());
        };
        self.begin_drag(
            DragSource::Tab(press.tab),
            DragCarry::Tab(TabCarry {
                grab,
                origin: index,
                offset: 0.0,
                moved: false,
                home,
            }),
            position,
            // A tab is carried *inside* the strip, so "back where it came from"
            // is a slot rather than a rectangle, and J120's settle already puts
            // it there. A home rectangle would be a second, coarser answer to a
            // question the run answers exactly.
            None,
        )
    }

    /// The tab list's arm of [`Runtime::survey_drop`] (K123-K125), on whichever
    /// axis it is on.
    ///
    /// The two sources ask the run for different things and measure it
    /// differently, which is why they are two arms rather than one with a flag.
    /// A tab already in the run is a *body* sliding along it and it swaps with a
    /// neighbour once it has covered half of it ([`seats::reorder_target`]); a
    /// pane arriving from the layout has no body in the run yet, so the only
    /// operand is the pointer against the slot midpoints
    /// ([`seats::insert_index_at`], K125).
    ///
    /// Neither arm knows which surface it is judging, because a
    /// [`seats::TabRun`] does not say: the mids, the half and the pointer's
    /// coordinate all arrive already projected onto the axis that run is on.
    pub(in crate::runtime) fn survey_strip(
        &self,
        source: &DragSource,
        run: &seats::TabRun,
        position: PhysicalPosition<f64>,
        seam: &mut Option<usize>,
    ) -> Option<DropLanding> {
        let slot_mids = run.mids();
        // **The seam band, asked once for both arriving payloads** (user ruling
        // 2026-09-06).
        //
        // Read here rather than inside each arm because it is one sentence about
        // one pointer, and because the two arms below must not be able to
        // disagree about which seam the hand is in: the latch is a single number
        // and a second reader that re-derived it would be a second hysteresis
        // with its own history.
        //
        // **A tab already in the run is not asked it at all.** That arm is a
        // reorder — a body sliding along the list, judged against its neighbours
        // rather than against the pointer ([`seats::reorder_target`]) — and it
        // has no "into that tab" verb for the seam to have priority over. The
        // ruling is about the two verbs a list offers something that is *not* in
        // it yet, so a tab's drag leaves the latch empty rather than filling it
        // with a number nothing downstream will read.
        let aim = (!matches!(source, DragSource::Tab(_)))
            .then(|| {
                run.aim(
                    position.x,
                    position.y,
                    self.window.renderer.scale_factor() as f32,
                    *seam,
                )
            })
            .flatten();
        *seam = match aim {
            Some(seats::StripAim::Insert(index)) => Some(index),
            Some(seats::StripAim::Into(_)) | None => None,
        };
        // **What the pointer names, in the two shapes the arms below want it in.**
        //
        // `over` is the entry being aimed at, and the band's whole effect is that
        // it is `None` inside a seam: an insertion and a hand-over are the two
        // pictures this surface can draw and the ruling says they are exclusive
        // (「插入线与并入预览互斥」 — the line named there was struck the same
        // day, §7.1.6k⁶, and the picture left standing for an insertion is the
        // stand-in's own slot), so the seam does not merely outrank the
        // hand-over, it withholds the fact the hand-over is built out of.
        //
        // `insert_at` is where a new entry would land. Inside a seam it is the
        // seam's own index — the two numberings are one numbering, which is why
        // [`seats::TabRun::seams`] counts the head and the tail — and outside one
        // it is the midpoint walk that has always answered here, unchanged, so
        // every pointer the band does not claim gets exactly the answer it got
        // before this ruling.
        let over = match aim {
            Some(seats::StripAim::Into(index)) => self.window.tabs.get(index).map(|tab| tab.id),
            Some(seats::StripAim::Insert(_)) | None => None,
        };
        let insert_at = match aim {
            Some(seats::StripAim::Insert(index)) => index,
            Some(seats::StripAim::Into(_)) | None => {
                seats::insert_index_at(&slot_mids, run.pos(position.x, position.y))
            }
        };
        match source {
            DragSource::Tab(tab) => {
                let tab = *tab;
                let index = self
                    .window
                    .tabs
                    .iter()
                    .position(|candidate| candidate.id == tab)?;
                let half = run.half(index)?;
                let mid = *slot_mids.get(index)?;
                let offset = self.track_grabbed(position)?;
                Some(DropLanding::StripReorder {
                    slot: seats::reorder_target(
                        &slot_mids,
                        &self
                            .window
                            .tabs
                            .iter()
                            .map(|tab| tab.pinned)
                            .collect::<Vec<_>>(),
                        index,
                        mid + offset,
                        half,
                    ),
                })
            }
            // K124 — only while both halves would be tabs. G84 is one reason and
            // it is a rule of the tree rather than of the gesture: a tree may not
            // be emptied, so the last pane has nowhere to be torn to.
            //
            // I106 is the second. The mock-up's guard here is `paneCount > 1`
            // because in the mock-up a pane is only a subtree; here it is a
            // subtree *and* a shell, so the question is not "is anything left"
            // but "is the thing leaving something the strip can hold". Drawing
            // an insertion caret in the strip for a tear-out that the release
            // cannot perform is the silent refusal M147 forbids, in the one place
            // that has no dashed box to wear instead.
            //
            // N158 clamps the slot here rather than at the commit, so the caret
            // the user watches and the slot the release inserts at are one
            // number — see [`strip_insert_slot`].
            // **[`seats::PaneOffers`] is §7.1.6b′ ② and it is asked of the
            // run**, so this arm goes on not knowing which surface it is
            // judging. A card column is the tab list of *one window* drawn
            // beside the tab it is showing, and what it withholds has to be a
            // fact about the surface rather than a second reading of
            // `window.focus_mode` here — R3's whole shape is that
            // `Runtime::tab_run` is the one place the surface is chosen and
            // everything under it takes a [`seats::TabRun`] — and it has to be
            // its own field rather than "has no slots", because since 2026-08-20
            // the column has slots.
            //
            // The user's 2026-08-23 ruling split that field into two offers and
            // the ruling of 2026-08-29 granted the column both of them, so every
            // surface in this build now answers `BOTH`. This arm did not have to
            // learn either ruling, which is the point of it living on the run —
            // a card column's blank makes a tab by walking the very same
            // `insert_index_at` and `strip_insert_slot` below.
            //
            // **Two offers, and which one this pointer is asking for is
            // [`pane_strip_landing`]'s** (§7.1.6k). The run answers both questions
            // off the slots it already carries, and since 2026-09-06 it answers
            // them as one — [`seats::TabRun::aim`] above, which is `slot_at`
            // ("whose tab is under my hand") and `insert_index_at` ("between
            // which two would a new one land") with the seam band deciding which
            // of the two the pointer is asking.
            DragSource::Pane(leaf) => {
                pane_strip_landing(
                    run.pane_offers,
                    over,
                    leaf.tab,
                    // **§7.1.6k″ — where the stage is, which the spring moves.**
                    // Read here rather than remembered on the drag for the
                    // reason every other reading of it is: `active_tab` is the
                    // one place this window says which tree is on screen, and a
                    // survey that kept its own copy would go on answering about
                    // a stage that had already moved under it.
                    self.window.tabs[self.window.active_tab].id,
                    // Asked of every pointer move rather than at the release, and
                    // that ordering is M147's: refuse at the release and the tab
                    // stays lit right up until the hand opens on nothing.
                    over.is_some_and(|tab| self.pane_adopt_fits(*leaf, tab)),
                    self.tear_out_is_hostable(*leaf).then(|| {
                        // N158 clamps the slot here rather than at the commit, so
                        // the caret the user watches and the slot the release
                        // inserts at are one number — see [`strip_insert_slot`].
                        strip_insert_slot(
                            insert_at,
                            &self
                                .window
                                .tabs
                                .iter()
                                .map(|tab| tab.pinned)
                                .collect::<Vec<_>>(),
                        )
                    }),
                )
            }
            // **P85/S3's tab-strip verbs, landed** (user ruling 2026-07-17;
            // recorded as unbuilt 2026-08-13, revised with §7.1.6h, built
            // 2026-08-30).
            //
            // The mock-up's `fileToTab` makes "a fresh workspace holding one
            // preview pane" and `folderToTab` makes one holding a files column.
            // The note that stood here listed the three layers that once made
            // neither representable — a hundred `Deref` sites resolving to *the
            // focused shell*, a `Seats` carrying a mandatory `terminal: SeatId`,
            // and a strip whose identity paths were all built out of a shell —
            // and recorded that the sessionless-tab slice had taken all three
            // down, leaving only the **gesture** missing. This is the gesture.
            //
            // It is read off the very same two questions a pane's is
            // ([`pane_strip_landing`]), asked of the same run, so a card column
            // gets both verbs without a line of its own: `slot_at` for "whose
            // tab is under my hand" and `insert_index_at` for "between which two
            // would a new one land". What the two mean for a path is
            // [`row_strip_landing`]'s, and what a room will take is
            // [`Runtime::row_adopt_fits`]'s — asked on every pointer move rather
            // than at the release, which is M147's ordering: refuse at the
            // release and the tab stays lit right up until the hand opens on
            // nothing.
            DragSource::Row(payload) => row_strip_landing(
                over,
                over.is_some_and(|tab| self.row_adopt_fits(payload.kind, tab)),
                // N158's clamp, here rather than at the commit, so the caret
                // the user watches and the slot the release inserts at are
                // one number — see [`strip_insert_slot`].
                strip_insert_slot(
                    insert_at,
                    &self
                        .window
                        .tabs
                        .iter()
                        .map(|tab| tab.pinned)
                        .collect::<Vec<_>>(),
                ),
            ),
        }
    }

    /// **N157's precondition**: whether tearing this pane out would leave two
    /// tabs this window can hold.
    ///
    /// Both halves are asked, and both have to answer, because a tear-out makes
    /// two tabs rather than moving one pane: the pane that leaves becomes a tab
    /// on its own, and what stays behind has to go on being one.
    ///
    /// **What stays** is `tear_out`'s question and it is G84's: a tree may not be
    /// emptied, so the last pane in a tab has nowhere to be torn to and `tear_out`
    /// answers `None` for it. The mock-up's `paneCount > 1` is inside that answer
    /// rather than beside it. Everything else survives by construction now that
    /// panes own sessions — the shells of the leaves that stayed stay with them.
    ///
    /// **What leaves** is [`pane_can_become_a_tab`]'s question. It was I106's —
    /// a strip entry needs a shell, so a Terminal pane may go and a files column
    /// or a preview may not — and §7.1.6h retired that: all three may go now, and
    /// only a leaf this build cannot read is turned away. This used to be
    /// `tab_can_host` asked of both halves, and it was false for *every* pane —
    /// with one shell to a tab, either the pane leaving was the terminal and what
    /// stayed had none, or it was not and what left had none. Panes own sessions
    /// today, so the honest question is no longer about the trees at all but
    /// about the one seat that is moving.
    ///
    /// **Asked of the pane's own tab and never of the tab on screen** (§7.1.6k).
    /// The spring can leave those two apart for the rest of a gesture, and the
    /// question "may this pane become a tab" is about the tree it is standing in
    /// rather than about the tree being drawn.
    fn tear_out_is_hostable(&self, leaf: LeafId) -> bool {
        let Some(tab) = self.tab_state(leaf.tab) else {
            return false;
        };
        tab.seats
            .tear_out(&self.seat_metrics(), leaf.seat)
            .is_some()
            && tab
                .seats
                .tree()
                .find_seat(leaf.seat)
                .is_some_and(|seat| pane_can_become_a_tab(seat.kind))
    }

    /// **What this window's tab list offers a payload another window is
    /// holding** (multiwindow slice F2).
    ///
    /// [`Runtime::survey_strip`]'s counterpart for a pointer this window will
    /// never hear about, and it is deliberately the *same* table: the run's own
    /// [`seats::PaneOffers`], the run's own `slot_at`, and
    /// [`pane_strip_landing`]. Whatever a card column offers its own window's
    /// panes it offers a visitor's, and it does not have to learn that this
    /// slice happened — which is why the ruling of 2026-08-29 reached the other
    /// window's column for free: [`Runtime::tab_run`] hands this function the
    /// focus column in a window that is in focus mode, exactly as it hands
    /// [`Runtime::survey_strip`] one.
    ///
    /// **The tab list is the whole door, and the body offers nothing.** That is
    /// F2's own shape — 「拖到另一扇 Folio 窗的 tab 条 = 移入」 — and the
    /// alternative was rejected where the plan asked for it to be written down
    /// (*"拖到目标窗正文(= 无落点)"*): a pointer over a foreign terminal that tore
    /// a window off would be one gesture meaning two things depending on which
    /// window happened to be underneath.
    ///
    /// **A tab arriving reads as [`DropLanding::StripExtract`]**, and that is a
    /// reuse rather than a pun: what that landing has always named is *this run
    /// gains an entry at this slot*, drawn as the stand-in
    /// ([`Runtime::strip_stand_in`]) the reader is about to see become a tab.
    /// What differs is only who performs it, and no foreign landing is ever
    /// handed to [`super::mouse::release_verdict`] — [`super::windows::broker_verdict`] is the
    /// verdict for a hand that opened somewhere else.
    pub(crate) fn foreign_strip_landing(
        &self,
        cargo: &DragSource,
        cargo_tree: Option<&bt_layout::LayoutNode>,
        screen: (f64, f64),
    ) -> Option<DropLanding> {
        // **Four stations, because this answer has four ways to be nothing and a
        // photograph can tell them apart from none of them** (user report
        // 2026-08-27 ②, *"跨窗落点恒为末尾"*). A reader watching a tab land in the
        // wrong slot is watching the end of a chain whose every hop is invisible:
        // this window has no origin to subtract, or no run to ask, or the pointer
        // is outside its band, or the walk answered a number. `BT_MOUSE_TRACE` is
        // forensic apparatus and nothing else — see [`mouse_trace`] — and these
        // are the three numbers the chain is made of: the midpoints, the raw walk
        // and the clamped slot. The two stations further down the road
        // ([`Runtime::hand_over_across_windows`],
        // [`FolioApp::settle_arrival`]) complete it.
        let Some(position) = self.screen_to_client(screen) else {
            self.mouse_trace(|| "foreign_strip_landing at=no-client-origin".to_owned());
            return None;
        };
        let Some(run) = self.tab_run(Instant::now()) else {
            self.mouse_trace(|| "foreign_strip_landing at=no-run".to_owned());
            return None;
        };
        if !run.contains(position.x, position.y) {
            self.mouse_trace(|| {
                format!(
                    "foreign_strip_landing at=outside-band client=({:.1},{:.1}) band={:?}",
                    position.x, position.y, run.band
                )
            });
            return None;
        }
        let mids = run.mids();
        let pinned = self
            .window
            .tabs
            .iter()
            .map(|tab| tab.pinned)
            .collect::<Vec<_>>();
        // N158's clamp, on this window's own partition: the slot the visitor
        // watches is the slot the hand-over inserts at.
        let raw = seats::insert_index_at(&mids, run.pos(position.x, position.y));
        let slot = strip_insert_slot(raw, &pinned);
        self.mouse_trace(|| {
            format!(
                "foreign_strip_landing at=slot screen=({:.1},{:.1}) client=({:.1},{:.1}) \
                 axis={:.1} mids={mids:?} tabs={} raw={raw} slot={slot}",
                screen.0,
                screen.1,
                position.x,
                position.y,
                run.pos(position.x, position.y),
                pinned.len()
            )
        });
        match cargo {
            // A whole tab has one offer here and it does not depend on the run's
            // pane bits: those say what a *pane* may do to a tab list, and a tab
            // arriving in a tab list is the thing a tab list is for. A card
            // column takes it for the same reason it takes a reorder — the column
            // *is* the tab list of that window (§7.1.6b′ ①).
            DragSource::Tab(_) => Some(DropLanding::StripExtract { slot }),
            DragSource::Pane(leaf) => {
                let over = run
                    .slot_at(position.x, position.y)
                    .and_then(|index| self.window.tabs.get(index))
                    .map(|tab| tab.id);
                pane_strip_landing(
                    run.pane_offers,
                    over,
                    // The pane's own tab, which cannot be in *this* window's run
                    // — so the "resting on its own tab" arm is unreachable from
                    // here, and reachable from `survey_strip` exactly as before.
                    // §7.1.6k″'s `showing` is handed in for the same reason and
                    // is equally unreachable: `over` can never equal `holding`
                    // here, so neither half of that condition is ever the one
                    // deciding. This window's own stage is the honest answer to
                    // "which tree is on screen" all the same.
                    leaf.tab,
                    self.window.tabs[self.window.active_tab].id,
                    over.is_some_and(|tab| {
                        cargo_tree.is_some_and(|tree| self.arrival_fits(tab, tree))
                    }),
                    // **A lone pane may cross a boundary even though it may not
                    // be torn out where it stands.** G84 refuses to empty a tree,
                    // which is why `tear_out_is_hostable` says no at home; over
                    // another window there is nothing to empty, because the tab
                    // it is the whole of travels with it. That is F1c's own
                    // sentence — 「独 pane 跳过升格那半段」 — and this is the
                    // surface it is said on.
                    Some(slot),
                )
            }
            // **§7.1.1's two tab-strip verbs, over somebody else's glass** — and
            // it is the same table asked the same way, because the payload is a
            // *path*: nothing has to travel for this window to open it, and
            // `cargo_tree` is `None` for a row precisely because there is no tree
            // to bring.
            DragSource::Row(payload) => {
                let over = run
                    .slot_at(position.x, position.y)
                    .and_then(|index| self.window.tabs.get(index))
                    .map(|tab| tab.id);
                row_strip_landing(
                    over,
                    over.is_some_and(|tab| self.row_adopt_fits(payload.kind, tab)),
                    slot,
                )
            }
        }
    }

    /// The tab with this id, by identity.
    pub(crate) fn tab_state(&self, tab: TabId) -> Option<&TabState> {
        self.window
            .tabs
            .iter()
            .find(|candidate| candidate.id == tab)
    }

    /// Where in the strip the tab with this id stands.
    pub(crate) fn tab_slot_of(&self, tab: TabId) -> Option<usize> {
        self.window
            .tabs
            .iter()
            .position(|candidate| candidate.id == tab)
    }

    /// **K126/N163 — the hand has left the strip.**
    ///
    /// Two things happen at that boundary and the mock-up does both in one place
    /// (6909-6919), because they are one sentence: the tab stops being carried
    /// along the run and the *view* goes back to where the gesture set out from.
    ///
    /// `releaseGrabbed(true)` is the first half — the tab falls into whatever
    /// slot the live reorder left it in, sliding rather than jumping, and the
    /// ghost takes over as the thing under the pointer. Nothing is committed by
    /// it: the reorder was already applied, and letting go over open air still
    /// takes it home (J120).
    ///
    /// The second half is press-activation's counterpart. Pressing a background
    /// tab activates it so you can see what you have picked up, which means the
    /// layout on screen is now the *dragged* tab's — and a tab cannot be merged
    /// into itself (K129). Aiming below the strip says "now place A somewhere in
    /// the layout I was in", so the view flips back to
    /// [`TabCarry::home`] and the merge gets a target. Without this the whole of
    /// K's lower half is unreachable for a tab: every pointer below the strip
    /// would be over the dragged tab's own layout, and K129 would answer nothing
    /// every time.
    ///
    /// Idempotent by construction, which matters because a pointer moves many
    /// times outside the strip and this runs on all of them: the slide home only
    /// has an offset to run down once, and the flip's own condition is false the
    /// moment it has happened.
    pub(in crate::runtime) fn leave_strip(
        &mut self,
        drag: &mut Drag,
        position: PhysicalPosition<f64>,
    ) -> Result<()> {
        let (Some(tab), Some(mut carry)) = (drag.tab(), drag.tab_carry()) else {
            return Ok(());
        };
        // A collapsed rail answers no run at all, and that reads correctly here:
        // with no tab list on screen the pointer is outside it wherever it is,
        // so the tab slides home and the view flips back exactly as it does for
        // a pointer over the terminal.
        if self
            .tab_run(Instant::now())
            .is_some_and(|run| run.contains(position.x, position.y))
        {
            return Ok(());
        }
        if carry.offset != 0.0
            && let Some(index) = self
                .window
                .tabs
                .iter()
                .position(|candidate| candidate.id == tab)
        {
            self.window.tabs[index]
                .flip
                .displace(carry.offset, Instant::now(), self.app.motion);
            carry.offset = 0.0;
            drag.carry = DragCarry::Tab(carry);
        }
        if carry.home != tab
            && self.window.tabs[self.window.active_tab].id == tab
            && let Some(home) = self
                .window
                .tabs
                .iter()
                .position(|candidate| candidate.id == carry.home)
        {
            self.activate_tab(home, false)?;
        }
        Ok(())
    }

    /// The live half of [`DropLanding::StripReorder`]: put the strip in the order
    /// the hand is asking for, and answer with where the tab now sits.
    ///
    /// The reorder is *applied*, not previewed. That is the mock-up's
    /// `reorderWhileDragging` (6835) and the reason it can be: the strip has one
    /// axis and one kind of occupant, so the arrangement the drop would produce
    /// is a thing the strip can simply be in while you are still deciding.
    pub(in crate::runtime) fn settle_strip_reorder(
        &mut self,
        tab: TabId,
        mut carry: TabCarry,
        to: usize,
        position: PhysicalPosition<f64>,
    ) -> TabCarry {
        let Some(index) = self
            .window
            .tabs
            .iter()
            .position(|candidate| candidate.id == tab)
        else {
            return carry;
        };
        let Some(offset) = self.track_grabbed(position) else {
            return carry;
        };
        if to == index {
            carry.offset = offset;
            return carry;
        }
        self.move_tab_with_flip(index, to, Instant::now(), Some(tab));
        carry.moved = true;
        // Its slot has moved, so the distance from the slot to the hand has
        // changed with it (mock-up 6727-6729).
        carry.offset = self.track_grabbed(position).unwrap_or(offset);
        carry
    }

    /// Move a tab between slots and let every tab the move displaced slide into
    /// its new one — K117's FLIP.
    ///
    /// The order changes first and the animation is derived from the difference,
    /// which is what makes this FLIP rather than a hand-written slide: nothing
    /// here has to know *why* the strip re-laid out, only that it did.
    ///
    /// `skip` is the tab in hand, which does not take part: it is already
    /// somewhere of its own choosing, and inverting it back to a slot it is not
    /// in would tear it out from under the pointer (K117).
    pub(crate) fn move_tab_with_flip(
        &mut self,
        from: usize,
        to: usize,
        now: Instant,
        skip: Option<TabId>,
    ) {
        if from == to || from >= self.window.tabs.len() || to >= self.window.tabs.len() {
            return;
        }
        let motion = self.app.motion;
        let active = self.window.tabs[self.window.active_tab].id;
        let before = self.slot_starts(now);
        let was = self
            .window
            .tabs
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>();
        let tab = self.window.tabs.remove(from);
        self.window.tabs.insert(to, tab);
        // Everything keyed on a slot has to be re-derived from identity after the
        // order changes — the active tab most of all, because its index is what
        // the session file records.
        self.window.active_tab = self.tab_index(active);
        let after = self.slot_starts(now);
        for (old_index, id) in was.into_iter().enumerate() {
            if skip == Some(id) {
                continue;
            }
            let new_index = self.tab_index(id);
            let (Some(old_start), Some(new_start)) = (before.get(old_index), after.get(new_index))
            else {
                continue;
            };
            let delta = old_start - new_start;
            if delta != 0.0 {
                self.window.tabs[new_index]
                    .flip
                    .displace(delta, now, motion);
            }
        }
    }

    /// **N159/K124 and N161/K125 — the strip's half of a tab merging into a
    /// layout.**
    ///
    /// [`absorb_tab_into_layout`] has the tab-to-tab half, N160's two halves
    /// included, and is a free function so that it can be run over two
    /// constructed `TabState`s in a test. This is what only the window can do:
    /// find the source tab, hand the pair over, take the source's entry out of
    /// the strip, and — for N161 — put the tab the displaced pane became into the
    /// strip at the slot the source is vacating.
    ///
    /// **The source tab is removed without [`Runtime::close_tab`], and that is a
    /// ruling rather than a shortcut.** `close_tab` records the tab into Recent,
    /// shuts its shells down and can close the window when it was the last one.
    /// Every one of those is wrong here: the tab did not close, it was **absorbed**
    /// — its shells are alive in another tab, reopening it from Recent would
    /// reopen something that is still running, and the window is not emptier than
    /// it was. So the entry is taken out of the run and nothing else happens, with
    /// the assertion that it is leaving nothing behind (T226).
    ///
    /// **L139 — the displaced pane takes the slot the source tab is vacating.**
    /// One tab left the strip and one arrives, in the same place, which is what
    /// makes a replace read as a trade rather than as two unrelated events. The
    /// slot goes through [`strip_insert_slot`] like every other cross-boundary
    /// insertion, because the strip the arrival lands in is the one the removal
    /// just shortened and its pinned run may now start somewhere else.
    ///
    /// `active_tab` is adjusted for both the removal and the insertion rather
    /// than re-derived, for the reason `move_tab_with_flip` states: it is an
    /// index into a run that just changed length, and the tab it must go on
    /// naming is the one the user is looking at — the target, which does not move.
    pub(in crate::runtime) fn absorb_tab(
        &mut self,
        source: TabId,
        arrived: &[(SeatId, SeatId)],
        displaced: Option<bt_layout::Seat>,
    ) -> Result<()> {
        let Some(index) = self.window.tabs.iter().position(|tab| tab.id == source) else {
            return Ok(());
        };
        // K129 already forbids a tab being dropped on its own layout, and
        // `leave_strip` is what makes a cross-tab drop reachable at all (J107).
        debug_assert_ne!(
            index, self.window.active_tab,
            "K129: a tab cannot merge into the layout it is already showing"
        );
        // **Minted whether or not the merge ejects anything** (F1b). This used to
        // be a reservation that only became a number when a pane was pushed out;
        // under an allocator that never reuses, a number handed back is a number
        // that can arrive twice, so an unspent one is simply spent. A gap in the
        // numbering is invisible and free.
        let id = self.app.tab_ids.mint();
        let render_physical =
            presentation_physical_size(self.window.renderer.presentation_geometry());
        let renderer = &self.window.renderer;
        // Copied out before the two-tab borrow: the merged layout lands in this
        // same window, so it answers to whoever owns this window's size — and to
        // whatever the window's rail is currently keeping clear.
        let policy = self.window.size_policy;
        let rail = self.rail_posture();
        let chrome = self.platform_chrome();
        let (from, into) = two_tabs_mut(&mut self.window.tabs, index, self.window.active_tab);
        let ejected =
            absorb_tab_into_layout(from, into, arrived, displaced.as_ref(), id, |seats| {
                let (layout, overflow, _, _) =
                    solve_seats(seats, renderer, render_physical, policy, rail, chrome);
                (layout, overflow)
            });
        debug_assert!(
            self.window.tabs[index].sessions.is_empty(),
            "T226: the absorbed tab is leaving with shells still filed under it"
        );
        // **And every page the merged tab was holding** (§7.10 ④‴). `arrived` is
        // the renumbering the plan wrote down, which is exactly the list this
        // needs; the two tabs are the one being absorbed and the one on screen.
        // Without it, a tab merged into another one's layout has its browsers
        // closed a frame later by `advance_web_page`, because it asks whether the
        // page's own tab still has that seat and that tab has just left the strip.
        let into_id = self.window.tabs[self.window.active_tab].id;
        let moved: Vec<(LeafId, LeafId)> = arrived
            .iter()
            .map(|(was, now)| {
                (
                    LeafId {
                        tab: source,
                        seat: *was,
                    },
                    LeafId {
                        tab: into_id,
                        seat: *now,
                    },
                )
            })
            .collect();
        self.carry_the_pages_of_moved_panes(&moved)?;
        self.carry_the_recordings_of_moved_panes(&moved);
        absorb_tab_into_strip(
            &mut self.window.tabs,
            &mut self.window.active_tab,
            index,
            ejected,
        );
        Ok(())
    }

    /// **Let go over the run's padding** — [`DragRelease::Extract`]'s two hands.
    ///
    /// One verdict and two payloads, dispatched here rather than inside
    /// [`super::mouse::release_verdict`], because the verdict is a fact about the *landing* and
    /// this is a fact about the *hand*: the run gains an entry at this slot
    /// either way, and what that entry is made of is the payload's business.
    pub(in crate::runtime) fn commit_strip_extract(
        &mut self,
        drag: &Drag,
        slot: usize,
    ) -> Result<bool> {
        match &drag.source {
            DragSource::Row(payload) => {
                let payload = payload.clone();
                self.commit_row_into_new_tab(&payload, slot)
            }
            DragSource::Pane(_) | DragSource::Tab(_) => self.commit_pane_extract(drag, slot),
        }
    }

    /// **Let go on one of the run's own entries** — [`DragRelease::Adopt`]'s two
    /// hands, and [`Runtime::commit_strip_extract`]'s argument one landing over.
    pub(in crate::runtime) fn commit_strip_adopt(
        &mut self,
        drag: &Drag,
        target: TabId,
    ) -> Result<bool> {
        match &drag.source {
            DragSource::Row(payload) => {
                let payload = payload.clone();
                self.commit_row_into_tab(&payload, target)
            }
            DragSource::Pane(_) | DragSource::Tab(_) => self.commit_pane_adopt(drag, target),
        }
    }

    /// **§7.1.1 — a file row let go on the tab strip becomes a tab** (user
    /// ruling 2026-07-17: 「文件/图片拖到标签条 = 成为新 tab(新工作区含单个预览
    /// pane,缓冲生于新 tab 自己的池,插位钳在 pinned 分区之后)」), and a folder row
    /// becomes a files tab rooted there (「拖到标签条=新 files tab(即刻激活)」).
    ///
    /// **The tab is built through [`create_tab_state`], which is the only door
    /// there is.** The two shapes it is handed are the two `reopen_recent`
    /// already hands it for a `Seed::Preview` and a `Seed::Files` — a lone
    /// Preview leaf, or a lone Files leaf carrying `FILES_W` and the root the
    /// payload names — so "a file tab" and "a folder tab" mean here exactly what
    /// they mean when one comes back out of Recent, rather than nearly that.
    ///
    /// **The buffer is born in the new tab's own pool**, which is the ruling's
    /// own clause and is true by construction rather than by arrangement: a pool
    /// belongs to a `TabState`, this tab is a new one, and the page is opened
    /// after the tab is on the strip and activated — through
    /// [`Runtime::open_preview_onto`], the same door a double-click in the tree
    /// takes. Nothing is taken out of the tab the row was dragged from, and there
    /// is nothing there to take: a row is a *path*, and the tree it came out of
    /// holds no buffer for it.
    ///
    /// **The new tab is activated, and that overrides half of a sentence.**
    /// §7.1.1 says a folder dropped here makes a files tab 「即刻激活」 and says
    /// nothing about a file's; N157's tear-out, the nearest precedent, explicitly
    /// does *not* activate. The user's ruling of 2026-08-30 makes the two one:
    /// dragging a row out of a tree onto the strip is asking to look at that
    /// file, and a tab that opened somewhere behind you is a gesture that
    /// appears to have done nothing. N157's own argument is untouched — a pane
    /// torn out is already on screen, so "take me there" would be taking you
    /// nowhere.
    ///
    /// The slot arrives already clamped past the pinned partition (N158, through
    /// [`strip_insert_slot`]); the `min` here is the ordinary bound on an
    /// insertion index and not a second opinion about the partition, exactly as
    /// it is in [`Runtime::extract_pane_into_new_tab`].
    pub(crate) fn commit_row_into_new_tab(
        &mut self,
        payload: &RowPayload,
        slot: usize,
    ) -> Result<bool> {
        let id = self.app.tab_ids.mint();
        // The id in the literal is a placeholder and the one that comes back is
        // the tab's: [`seats::Seats::lone_seat`] mints its own from 1, and the
        // content below has to be filed under the seat that will actually be
        // drawn. It is the same discipline `plan_drop`'s `arrived` enforces one
        // surface over — never spend a name the tree may not adopt.
        let (seats, seat, files) = match payload.kind {
            RowPayloadKind::File => {
                let (seats, seat) = seats::Seats::lone_seat(&bt_layout::Seat::new(
                    bt_layout::SeatId(1),
                    bt_layout::SeatKind::Preview,
                ));
                (seats, seat, BTreeMap::new())
            }
            RowPayloadKind::Folder => {
                let (seats, seat) = seats::Seats::lone_seat(
                    &bt_layout::Seat::new(bt_layout::SeatId(1), bt_layout::SeatKind::Files)
                        .with_fixed_extent(bt_layout::FILES_W),
                );
                (
                    seats,
                    seat,
                    BTreeMap::from([(
                        seat,
                        seats::FilesLeafState {
                            root: payload.path.display().to_string(),
                            ..seats::FilesLeafState::default()
                        },
                    )]),
                )
            }
        };
        let render_physical =
            presentation_physical_size(self.window.renderer.presentation_geometry());
        let born = LeafView::at(&mut self.app.gpu, &self.window.renderer, TextScale::ACTUAL)?;
        // Read before the call, which lends the registry out of `self.app`.
        let default_profile_id = self.default_profile_id();
        let rail_posture = self.rail_posture();
        let platform_chrome = self.platform_chrome();
        let (tab, _) = create_tab_state(
            id,
            seats,
            born,
            &self.window.renderer,
            render_physical,
            &self.window.pty_wake,
            &mut self.app.session_registry,
            None,
            &BTreeMap::new(),
            &files,
            // The page is opened after the tab is standing, through the door
            // every other open goes through — see this function's own note on
            // where the buffer is born.
            &PreviewRestore::default(),
            TabSeed {
                manual_name: None,
                // N158's argument, unchanged: a tab that has just been made by a
                // gesture is not a tab the user has promised to bring back every
                // time.
                pinned: false,
                // A new tab owns no launch's environment.
                carried_environment: None,
            },
            &self.app.profile_programs,
            &default_profile_id,
            &self.app.settings_store.loaded().default_profile,
            self.window.size_policy,
            rail_posture,
            platform_chrome,
            FormulaSwitches::from_settings(self.app.settings_store.loaded()),
            scrollback_quota(self.app.settings_store.loaded().scrollback_lines),
            self.app.settings_store.loaded().line_wrapping,
        )?;
        let slot = slot.min(self.window.tabs.len());
        self.window.tabs.insert(slot, tab);
        if slot <= self.window.active_tab {
            self.window.active_tab += 1;
        }
        self.apply_window_min_inner_size()?;
        self.activate_tab(slot, true)?;
        if payload.kind == RowPayloadKind::File {
            let surface = self.preview_here(seat);
            self.open_preview_onto(surface, payload.path.clone())?;
        }
        Ok(true)
    }

    /// **§7.1.1's second tab-strip verb — a row let go *on* a tab opens there**
    /// (user ruling 2026-08-30, and §7.1.6k's spring is what carries the hand to
    /// it: rest a quarter second on an entry and the view goes there with the
    /// payload still in the air).
    ///
    /// **Neither half of this is written here.** A file goes through
    /// [`Runtime::open_preview_file`] — the tree's own double-click — which is
    /// precisely the ruling's two cases in one door: the tab's landing preview
    /// pane if it has one (§7.1.1's 「预览 pane 中心=在该 pane 打开」), and a
    /// fresh preview split out at the fixed right seat if it has not (§7.1.1's
    /// 「预览固定右席」). A folder goes through
    /// [`Runtime::seat_a_files_column`], which is §7.1.1's own space verb for a
    /// folder — 「裂出新 files pane 根在该目录」 — arriving where and as wide as
    /// `Ctrl+Shift+B` puts one: the **leading** side of the root rim at
    /// `FILES_W`, never the trailing side the preview's fixed seat takes.
    ///
    /// **The two halves are asymmetric, and §7.1.1 is where the asymmetry comes
    /// from rather than this function.** A file has a reuse target and it is a
    /// ruling — P95's unlocked preview pane — so "open it in that tab" has
    /// somewhere to land before it splits anything. A folder has none: the
    /// drag's folder verbs are 「裂出新 files pane」 for a *space* and
    /// 「重新扎根」 only at **a files pane's own centre**, and a strip entry is
    /// not a pane centre. Re-rooting from here would also be the hard verb
    /// reached without the question about range that the ruling of 2026-08-25
    /// put in front of it (see `re_rooting_is_reached_only_after_the_question_
    /// about_range`), which is a door this gesture has no business opening.
    ///
    /// **The target is activated first, and this is where §7.1.6k's "the target
    /// is not activated" stops applying.** A pane adopted into another tab is a
    /// *pane*: it is visible in that tab's strip badge and waits there. A
    /// document opened into a tab you are not looking at is invisible, so the
    /// ruling that activates the new-tab half activates this half by the same
    /// sentence — you dragged a file out to look at it. It is also what makes
    /// the two doors above reachable at all: both are written against the tab on
    /// the stage, which is where every other reader of them means.
    pub(crate) fn commit_row_into_tab(
        &mut self,
        payload: &RowPayload,
        target: TabId,
    ) -> Result<bool> {
        let Some(index) = self.tab_slot_of(target) else {
            return Ok(false);
        };
        self.activate_tab(index, false)?;
        match payload.kind {
            RowPayloadKind::File => self.open_preview_file(payload.path.clone())?,
            RowPayloadKind::Folder => {
                // `None` is the solver refusing, which the survey already asked
                // about ([`Runtime::row_adopt_fits`]) — so it is reported the way
                // every refusal between a survey and a release is, by the gesture
                // having done nothing.
                self.seat_a_files_column(crate::FilesRoot::known(
                    payload.path.display().to_string(),
                ))?;
            }
        }
        Ok(true)
    }

    /// **A pane leaves one tab's tree and lands in another's, at a named aim** —
    /// the window's half of [`pane_into_tab`], and the one door both cross-tab
    /// gestures go through.
    ///
    /// The two gestures are §7.1.6k's *"松在 tab 上"* (the tab list, aiming at the
    /// end of the tree) and §7.1.6k′'s *"落在布局上"* (the stage, aiming at a
    /// zone). They differ in the [`seats::LayoutAim`] their callers hand in and
    /// in nothing else — which is the whole reason this is one function: the
    /// strip surgery below is fiddly, order-dependent and easy to get subtly
    /// wrong, and two copies of it would be two chances to.
    ///
    /// What is left here is what only a window can do: find the two entries, mint
    /// the id an eviction would spend, hand over the solver, and put back into
    /// the run whatever the move took out of it or pushed out of a tree.
    pub(crate) fn move_pane_across_tabs(
        &mut self,
        leaf: LeafId,
        target: TabId,
        aim: seats::LayoutAim,
    ) -> Result<bool> {
        let (Some(from), Some(into)) = (self.tab_slot_of(leaf.tab), self.tab_slot_of(target))
        else {
            return Ok(false);
        };
        if from == into {
            return Ok(false);
        }
        let metrics = self.seat_metrics();
        let arrival = PaneArrival {
            metrics: &metrics,
            viewport: self.window.seat_viewport,
            aim,
        };
        let watching = self.window.tabs[self.window.active_tab].id;
        let render_physical =
            presentation_physical_size(self.window.renderer.presentation_geometry());
        let renderer = &self.window.renderer;
        let policy = self.window.size_policy;
        let rail = self.rail_posture();
        let chrome = self.platform_chrome();
        let (source, host) = two_tabs_mut(&mut self.window.tabs, from, into);
        let moved = pane_into_tab(source, host, leaf.seat, &arrival, Some(watching), |seats| {
            let (layout, overflow, _, _) =
                solve_seats(seats, renderer, render_physical, policy, rail, chrome);
            (layout, overflow)
        });
        let Some(moved) = moved else {
            return Ok(false);
        };
        debug_assert!(
            self.window.tabs[into].seats.tree().contains(moved.landed),
            "§7.1.6k: the pane landed under an id its new tree does not have"
        );
        debug_assert!(
            moved
                .traded
                .is_none_or(|stood_in| self.window.tabs[from].seats.tree().contains(stood_in)),
            "B4: the pane traded for is not in the tree the traveller left"
        );
        // **Both journeys carry their pages** (§7.10 ④‴), and both are named
        // here because both are one re-key of a table that is the window's and
        // not a tab's. The trade's pair is read off the aim — a centre is the
        // only landing that displaces anybody, and the seat it displaces is the
        // one it aimed at — so there is no second search of a tree for it. One
        // call and not two, because a trade fills the traveller's old id with the
        // pane it traded with: the two re-keys have to be one transaction or the
        // second one lands on the first one's key.
        let mut moves = vec![(
            leaf,
            LeafId {
                tab: target,
                seat: moved.landed,
            },
        )];
        if let (seats::LayoutAim::SeatCentre(displaced), Some(stood_in)) = (aim, moved.traded) {
            moves.push((
                LeafId {
                    tab: target,
                    seat: displaced,
                },
                LeafId {
                    tab: leaf.tab,
                    seat: stood_in,
                },
            ));
        }
        self.carry_the_pages_of_moved_panes(&moves)?;
        self.carry_the_recordings_of_moved_panes(&moves);
        if moved.source_emptied {
            // The tab did not close — it was emptied by a move, and `close_tab`
            // would file a still-running shell into Recent and shut it down. This
            // is [`Runtime::absorb_tab`]'s door, for [`absorb_tab_into_strip`]'s
            // stated reason.
            //
            // **Nothing takes the vacated slot any more** (B4). The one thing
            // that ever did was a pane a centre had evicted, and a centre now
            // trades instead — which also means this branch and a centre are
            // mutually exclusive, because a trade never empties the tab it
            // traded out of.
            let follow = if watching == leaf.tab {
                target
            } else {
                watching
            };
            absorb_tab_into_strip(
                &mut self.window.tabs,
                &mut self.window.active_tab,
                from,
                None,
            );
            if let Some(index) = self.tab_slot_of(follow) {
                // Forced: the removal may already have left `active_tab` naming
                // this index, and what is owed is the whole way in — a re-solve, a
                // grid for the shells, a title — rather than the index alone.
                self.activate_tab(index, true)?;
            }
        }
        self.settle_seat_set_change()?;
        Ok(true)
    }

    /// The move itself, with no drag around it.
    ///
    /// Split out when `Move pane to new tab` joined the drag as a second door
    /// onto this verb (user ruling, 2026-08-16). One verb, two ways of asking —
    /// which is this window's rule for every gesture that also has a menu row,
    /// and it matters more here than usual: the whole point of the row is that
    /// the pane *moves*, sessions and scrollback intact, and a second
    /// implementation is exactly how a move quietly becomes a respawn.
    ///
    /// **The id comes back** (multiwindow slice F1c), because `Move pane to new
    /// window` is this verb and then the application's transfer, and the tab the
    /// second half moves is the one the first half made. `None` is the layout
    /// refusing to let the pane out — a lone pane, whose tree `close_seat` will
    /// not empty — and it is a fact the caller needs rather than a failure: a
    /// lone pane is already a whole tab, so the journey to a window of its own
    /// simply starts one step further along.
    pub(crate) fn extract_pane_into_new_tab(
        &mut self,
        leaf: LeafId,
        slot: usize,
    ) -> Result<Option<TabId>> {
        let metrics = self.seat_metrics();
        // Spent whether or not the layout lets the pane out — [`Runtime::absorb_tab`]'s
        // reason, and the same allocator.
        let id = self.app.tab_ids.mint();
        let render_physical =
            presentation_physical_size(self.window.renderer.presentation_geometry());
        let renderer = &self.window.renderer;
        // **The pane's own tab and not the one on screen** (§7.1.6k): the spring
        // can have moved the view since the hand closed, and a tear-out reaches
        // into the tree the pane is actually standing in.
        let Some(source) = self.tab_slot_of(leaf.tab) else {
            return Ok(None);
        };
        let seat = leaf.seat;
        let motion = self.app.motion;
        let policy = self.window.size_policy;
        let rail = self.rail_posture();
        let chrome = self.platform_chrome();
        let torn = tear_pane_into_tab(
            &mut self.window.tabs[source],
            &metrics,
            seat,
            id,
            Instant::now(),
            motion,
            |seats| {
                let (layout, overflow, _, _) =
                    solve_seats(seats, renderer, render_physical, policy, rail, chrome);
                (layout, overflow)
            },
        );
        let Some(torn) = torn else {
            return Ok(None);
        };
        // **The name the pane now answers to**, read off the tab that was just
        // built rather than re-derived: `seats::Seats::lone_seat` mints it, and a
        // tab with one pane has one seat, which is the seat its keyboard is on.
        let landed = LeafId {
            tab: id,
            seat: torn.focused_leaf,
        };
        // The survey already clamped this against the same strip (N158); the
        // `min` is the ordinary bound on an insertion index, not a second opinion
        // about the partition.
        let slot = slot.min(self.window.tabs.len());
        self.window.tabs.insert(slot, torn);
        if slot <= self.window.active_tab {
            self.window.active_tab += 1;
        }
        // **And the half that does not live on a `TabState`** (§7.10 ④‴): a page
        // is the window's, so `pane_into_new_tab` cannot have carried it and this
        // is where it follows the pane it is drawn in. A recording is the
        // window's for the same reason and follows by the same door (§7.44 ⑮).
        self.carry_the_pages_of_moved_panes(&[(leaf, landed)])?;
        self.carry_the_recordings_of_moved_panes(&[(leaf, landed)]);
        debug_assert!(
            self.sessions_match_terminals(),
            "item 6: a tear-out leaves the tab it left matching its own tree"
        );
        self.settle_seat_set_change()?;
        Ok(Some(id))
    }

    /// Where a tab is now, by identity.
    fn tab_index(&self, tab: TabId) -> usize {
        self.window
            .tabs
            .iter()
            .position(|candidate| candidate.id == tab)
            .unwrap_or(self.window.active_tab)
    }

    /// Open the tab-name editor (J99-J101, mock-up 5854-5870).
    fn open_rename(&mut self, tab: TabId) -> Result<()> {
        let Some(index) = self
            .window
            .tabs
            .iter()
            .position(|candidate| candidate.id == tab)
        else {
            return Ok(());
        };
        // Mock-up 5858-5859: a tab with no session to name does not open an
        // editor. This was J104's stub — "the guard exists and is asked, and
        // T5's files-only tab will be the first thing it turns away" — and T5
        // arrived, so it is a live gate. A folder tab and a file tab are
        // identified by a path on disk, which is not a field anybody can type
        // into; a tab whose identity leaf this build cannot read seeds nothing
        // at all, and a name written onto nothing could not be saved either.
        if !self.window.tabs[index]
            .seed(&self.app.session_registry)
            .is_some_and(|seed| seed.can_be_named())
        {
            return Ok(());
        }
        self.window.rename = Some(TabRename::open(
            tab,
            self.window.tabs[index].manual_name.as_deref(),
        ));
        // A caret that arrives mid-blink arrives invisible half the time.
        self.window
            .rename_blink
            .reset(Instant::now(), self.app.motion);
        self.refresh_chrome();
        self.present_chrome_change()
    }

    /// Close the editor, writing the draft through or throwing it away.
    ///
    /// "Escape restores and leaves; Enter and blur commit. Two paths, not
    /// three" (mock-up 5847-5849) — two outcomes, and [`RenameExit`]'s three
    /// exits, because the address field brought a door that can say no. Doing
    /// nothing when no editor is open is the point rather than an oversight:
    /// this is called from every blur-shaped event in the window, and most of
    /// the time there is nothing to blur.
    pub(crate) fn finish_rename(&mut self, exit: RenameExit) -> Result<()> {
        let Some(editor) = self.window.rename.take() else {
            return Ok(());
        };
        // **The draft's drawn run and a drag across it go with the editor**
        // (0.4.9 plan row 179): the run is a picture of this draft, and a
        // selection being drawn is drawn in this box — every exit is this one.
        self.window.drawn_fields.name = None;
        self.let_go_of_the_name_selection();
        let commit = exit.commits();
        // **The file the preview head names** (user ruling 2026-08-19). It
        // leaves through the same two paths a tab's name does — Enter, Escape
        // and blur — because it is the same editor; what differs is only what
        // committing writes, which here is a file moving on disk.
        // **B5 puts a second row on the same subject** (user ruling 2026-08-25):
        // the breadcrumb's last segment is that very file, so it commits through
        // this arm rather than growing one of its own. Two arms would be two
        // chances for a name to be moved on disk by different rules.
        if let RenameSubject::PreviewName { surface, source }
        | RenameSubject::PreviewCrumb { surface, source } = &editor.subject
        {
            if commit {
                self.rename_preview_file(*surface, source, editor.text())?;
            }
            self.refresh_chrome();
            return self.present_chrome_change();
        }
        // **A row of a files column** (B5). Not the arm above, because a row is a
        // *place on the disk* and not a document: there is no buffer to re-key,
        // no preview to follow, and the thing being renamed may be a folder.
        if let RenameSubject::FilesRow { leaf, key } = &editor.subject {
            if commit {
                let (leaf, key) = (*leaf, key.clone());
                self.rename_files_row(leaf, &key, editor.text())?;
            }
            self.refresh_chrome();
            return self.present_chrome_change();
        }
        // **A file or a folder that does not exist yet** (0.3). Not the arm
        // above, because there is nothing to move: what commits is a `create`,
        // and what a refusal means is different in kind. A rename refused leaves
        // the name it had; this one has no name to leave, so **Enter on a draft
        // the folder will not take keeps the field open** — the address bar's
        // sentence, for the address bar's reason, and it is Enter's sentence and
        // not blur's for that ruling's reason too: a blur has already left, and
        // re-opening the field it was leaving is how a box becomes unclosable.
        if let RenameSubject::FilesNew {
            leaf,
            parent,
            folder,
            ..
        } = &editor.subject
        {
            if commit {
                let (leaf, parent, folder) = (*leaf, parent.clone(), *folder);
                // **And the refusal is written onto the editor before the
                // editor goes back** (D8(a)): the box's own advisory is a
                // prediction of this answer, and the one thing a reader must
                // never be shown is a field that looks valid with Enter doing
                // nothing.
                if let Some(refusal) =
                    self.create_files_row(leaf, &parent, folder, editor.text())?
                    && exit.may_stay_open()
                {
                    let mut editor = editor;
                    editor.refuse(refusal);
                    self.window.rename = Some(editor);
                    self.refresh_chrome();
                    return self.present_chrome_change();
                }
            }
            self.refresh_chrome();
            return self.present_chrome_change();
        }
        // **The address a page's head names** (§7.7 ②). The same two paths, and
        // a third thing that is not a path: an address the door will not take
        // **leaves the editor open**. Enter on a refused address does nothing —
        // 「回车什么都不做、原来的页面原地不动」 — and the field goes on saying so
        // where it is being typed, which is the search capsule's own answer to a
        // regex that will not parse.
        //
        // **And that is Enter's sentence, not blur's** ([`RenameExit`], user
        // report 2026-08-24). A blur has already left; re-opening the field it
        // was leaving is how a `file:` page — refused by the address door on
        // every attempt, so every `.html` this product opens — became a name
        // cell nothing could close.
        if let RenameSubject::WebAddress { leaf } = editor.subject {
            // **An empty box is not an address the door refused — it is a draft
            // nobody finished** (§7.7 ⑨). The refusal above keeps the field open
            // so that what was typed can be corrected where it was typed, and
            // that is only an answer when something *was* typed: an empty field
            // reopened by its own blur is a field that cannot be left. It is the
            // box `Ctrl+Shift+L` opens on a page that has never been anywhere, so
            // the rule had to be stated before that door could exist at all —
            // and `would_go_to` had already stated it from the other side, where
            // an empty field is the one wrong-looking thing that does not light
            // up red.
            if commit && !editor.text().trim().is_empty() {
                let engine = self.app.settings_store.loaded().search_engine;
                let home = profiles::home_directory(&bt_pty::SystemShellEnvironment);
                let commit = {
                    let window = &mut *self.window;
                    window.web.get_mut(&leaf).map(|web| {
                        let folder = web.local_folder();
                        let frame = webhost::LocalFrame {
                            home: home.as_deref(),
                            folder: folder.as_deref(),
                        };
                        web.go_to(editor.text(), engine, frame, &window.compositor)
                    })
                };
                match commit {
                    Some(webhost::AddressCommit::Taken(outcomes)) => {
                        // The seat has been asked to go somewhere, so it is a
                        // page whatever comes back — a failure has a card of its
                        // own to stand on it. Spent before the outcomes are
                        // applied, because one of them can be the commit that
                        // would ask again.
                        self.forget_a_blank_page(leaf);
                        self.apply_web_outcomes(leaf, outcomes)?;
                    }
                    // **A local file that is not a page opens on this pane as a
                    // document** (M-SWEEP-048) — the door a file dropped here
                    // takes, on the surface the page is drawn on. The pane is
                    // the document's now, so a blank page minted for the field
                    // is not withdrawn under it.
                    Some(webhost::AddressCommit::Document(path)) => {
                        self.forget_a_blank_page(leaf);
                        let surface = self.surface_of_page(leaf);
                        self.open_preview_onto(surface, path)?;
                    }
                    Some(webhost::AddressCommit::Refused(refusal)) if exit.may_stay_open() => {
                        // Enter, refused: the field stays exactly where the
                        // typing is, and the page does not move. Nothing else on
                        // this path runs — a blank page kept for a field that is
                        // still open is a blank page still being used. What
                        // only the commit could know is said in the field.
                        let mut editor = editor;
                        if let Some(refusal) = refusal {
                            editor.refuse_address(refusal);
                        }
                        self.window.rename = Some(editor);
                        self.refresh_chrome();
                        return self.present_chrome_change();
                    }
                    // A blur the door refused falls through: the address was not
                    // taken, so the page does not move — and the field goes,
                    // because leaving is what a blur already is.
                    Some(webhost::AddressCommit::Refused(_)) | None => {}
                }
            }
            // Escape, a click away, or an empty box: the field is gone, and a
            // blank page that only ever existed to hold it goes with it.
            self.withdraw_a_blank_page(leaf)?;
            self.refresh_chrome();
            return self.present_chrome_change();
        }
        if commit
            && let Some(index) = self
                .window
                .tabs
                .iter()
                .position(|tab| Some(tab.id) == editor.tab())
        {
            let name = editor.committed_name();
            if self.window.tabs[index].manual_name != name {
                self.window.tabs[index].manual_name = name;
                // The seed reads `manual_name` (`TabState::term_leaf`), so the
                // vault, the session file and the restore prompt all pick the
                // new name up from here without a second write — and the OS
                // window title is the active tab's own.
                if index == self.window.active_tab {
                    self.want_title();
                }
                self.mark_session_dirty(Instant::now());
            }
        }
        // Unconditional, exactly as the mock-up's `finish` is (5885-5889): the
        // commonest exit is opening the editor, changing your mind and clicking
        // away, where the state is byte-identical to before and only the drawing
        // is wrong.
        self.refresh_chrome();
        self.present_chrome_change()
    }

    /// Route an event-loop tick to the press promise and the rename caret.
    pub(in crate::runtime) fn advance_tab_press_if_due(&mut self, now: Instant) -> Result<()> {
        let matured = self
            .held_tab_press_mut()
            .is_some_and(|press| press.matured(now));
        if !matured {
            return Ok(());
        }
        let tab = self
            .held_tab_press()
            .copied()
            .expect("a press that matured is a press")
            .tab;
        self.activate_tab(self.tab_index(tab), false)
    }

    pub(in crate::runtime) fn advance_rename_blink_if_due(&mut self, now: Instant) -> Result<()> {
        if self.window.rename.is_none() || !self.window.rename_blink.advance(now) {
            return Ok(());
        }
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// **Where a tab is now**, given the id it was named by.
    ///
    /// `None` when it has gone, which is an answer and not a failure: a palette
    /// row naming a tab whose shell exited while the reader was typing should
    /// do nothing, rather than do something to whichever tab moved up into its
    /// place.
    pub(in crate::runtime) fn tab_index_of(&self, tab: TabId) -> Option<usize> {
        self.window.tabs.iter().position(|found| found.id == tab)
    }

    /// A wheel notch over the tab strip, turned into horizontal motion (A7/A8).
    pub(in crate::runtime) fn scroll_tab_strip(&mut self, delta: MouseScrollDelta) -> Result<()> {
        let scale = self.window.renderer.scale_factor() as f32;
        let width = self
            .window
            .renderer
            .presentation_geometry()
            .swapchain_size
            .0 as f32;
        let geometry = seats::tab_strip_geometry(
            width,
            scale,
            self.platform_chrome(),
            &self.tab_trailers(Instant::now()),
            self.window.active_tab,
            self.window.tab_scroll,
        );
        let travel = match delta {
            MouseScrollDelta::LineDelta(x, y) => {
                // A strip has no lines of its own to count, so a notch moves one
                // wheel-amount of *this product's* line — the same distance the
                // terminal under it would have moved. A notch that changed length
                // depending on what it was over is a distance the hand has to
                // relearn at every surface.
                let line = self.line_height_subpixels().get() as f32
                    / bt_viewport::SUBPIXELS_PER_PX as f32;
                let amount =
                    match recoverable_wheel_scroll_amount(bt_platform::wheel_scroll_amount()) {
                        bt_platform::WheelScrollAmount::Lines(lines) => lines as f32 * line,
                        // A page of a horizontal scroller is a screenful of it.
                        bt_platform::WheelScrollAmount::Page => geometry.viewport[1],
                    };
                // A horizontal wheel says what it means. A vertical one over a
                // scroller that only has a horizontal axis is the case that has
                // to be translated, and translating it is why a one-axis mouse
                // can reach the far end of the strip at all.
                if x != 0.0 { x * amount } else { y * amount }
            }
            MouseScrollDelta::PixelDelta(position) => {
                // A trackpad gesture already speaks pixels, and it has both axes:
                // honour whichever one the fingers actually moved along.
                let (x, y) = (position.x as f32, position.y as f32);
                if x.abs() >= y.abs() { x } else { y }
            }
        };
        // Wheel-up reveals what lies to the left, which is a smaller offset.
        let scrolled = (self.window.tab_scroll - travel).clamp(0.0, geometry.max_scroll);
        if scrolled == self.window.tab_scroll {
            return Ok(());
        }
        self.window.tab_scroll = scrolled;
        // The strip moved under a stationary pointer, so what it is over changed
        // without the pointer having done anything.
        if let Some(position) = self.window.pointer_position {
            self.window.seat_pointer.hover = self.chrome_target_at(position);
        }
        if self.refresh_chrome() {
            self.present_chrome_change()?;
        }
        Ok(())
    }

    /// Retire shells that have exited, and the panes and tabs they emptied.
    ///
    /// Two levels now, because a shell exiting is a fact about a *pane*. A tab
    /// whose right-hand pane's shell exits loses that pane and keeps running;
    /// only when a tab has no live shell left has the tab itself ended. That is
    /// the same rule §7.1.4 already gives closing — the last pane closing is the
    /// tab closing — read from the other direction.
    ///
    /// `now` is the instant the reaper looks, read by the turn as it calls this: an exited
    /// shell's age and an ended tab's wait for its saves (S-6b) are judged against it.
    pub(in crate::runtime) fn reap_exited_tabs(&mut self, now: Instant) -> Result<()> {
        let active = self.window.active_tab;
        let mut exits = Vec::new();
        let mut active_exited_panes = Vec::new();
        let mut exited = Vec::new();
        // **Panes whose agent's end hands their shell back** (row 195), and whether a record ended.
        let mut hand_backs = Vec::new();
        let mut records_ended = false;
        // **The registry hears every exit, and keeps what it asks of its pane** (C1; the note's
        // §2.3): an exit is reported for the child the pane shows, and the agent's hand-back is the
        // ended child's pending effect, taken once.
        let registry = &mut self.app.session_registry;
        for (index, tab) in self.window.tabs.iter_mut().enumerate() {
            // A tab has ended when every shell it holds has ended. A tab in
            // probe mode holds no PTY at all and never ends this way.
            let mut any_live = false;
            let mut any_pty = false;
            let tab_id = tab.id;
            for (seat, pane) in tab.panes_mut() {
                // Asked of the record, which alone moves its successor.
                let restarting = pane.restart_in_flight();
                let crate::TerminalPane {
                    identity,
                    child,
                    session: leaf,
                    ..
                } = pane;
                let identity = *identity;
                let committed = match child {
                    crate::PaneChild::Committed(incarnation) => Some(*incarnation),
                    crate::PaneChild::None | crate::PaneChild::Reserved(_) => None,
                };
                // **A typed agent's turns end with its command** (0.4.10 plan row 75): the pane is
                // the shell's again. Its record ended with the command's run when the drain told
                // the registry the marks (C1; the note's §2.6).
                leaf.settle_agent_turn_command();
                // **A resume whose folder was gone started nothing** (row 195, review F3): the
                // pane's shell is owed in its place now, with the could-not-resume line — the
                // effect its not-started child's commit left, taken once.
                let not_started = committed
                    .filter(|_| leaf.shell_life().pty().is_none())
                    .and_then(|incarnation| registry.take_effect(identity, incarnation));
                match not_started {
                    Some(bt_workbench::session::ChildEnd::HandBack {
                        profile,
                        cwd,
                        failed,
                    }) => {
                        hand_backs.push((index, *seat, profile, cwd, failed));
                        any_live = true;
                        continue;
                    }
                    Some(bt_workbench::session::ChildEnd::Cleared) => records_ended = true,
                    Some(bt_workbench::session::ChildEnd::Unchanged) | None => {}
                }
                // A shell still being born is a shell this tab is about to have: the tab has not
                // ended while one of its panes is in birth.
                if leaf.shell_life().holds_its_tab() {
                    any_live = true;
                }
                let seen = leaf.shell_life().exit_age();
                let probe = leaf.probe_exit()?;
                if probe == crate::session_domain::ExitProbe::NoShell {
                    continue;
                }
                any_pty = true;
                match probe {
                    crate::session_domain::ExitProbe::NoShell => {}
                    crate::session_domain::ExitProbe::Running => any_live = true,
                    // **A shell is on its way into this pane's place** — a restart's, or the
                    // hand-back an agent's end asked for (row 195), whose reservation is the
                    // `HandBack` its shell is born under (the note's §2.3; none yet while that
                    // shell waits on its rows) — and the pane holds it as its successor until it
                    // lands or is refused: the arm below keeps the tab for it.
                    // **A predecessor may end while its successor is being born** (the note's
                    // case 5): the registry hears the exit and its effect is taken once — the
                    // successor's reservation stands and commits later — but the pane is the
                    // successor's to land into, so neither it nor its tab is retired here. Its
                    // shell is retired with it when the successor takes the seat
                    // (`take_the_seat`); a hand-back its end asks for is the restart already on
                    // its way, so its shell is not asked for again — but the end cleared the
                    // pane's agent record as a `Cleared` end does, and the saved session must
                    // stop holding it either way, or a crash while the successor waits (or after
                    // its refusal) resumes the agent that ended.
                    crate::session_domain::ExitProbe::Exited { code } if restarting => {
                        if let Some(incarnation) = committed {
                            registry.child_exited(identity, incarnation, exit_cause(code));
                            if let Some(
                                bt_workbench::session::ChildEnd::Cleared
                                | bt_workbench::session::ChildEnd::HandBack { .. },
                            ) = registry.take_effect(identity, incarnation)
                            {
                                records_ended = true;
                            }
                        }
                        any_live = true;
                    }
                    crate::session_domain::ExitProbe::Exited { code } => {
                        let elapsed = seen.unwrap_or_else(|| {
                            leaf.shell_life()
                                .pty()
                                .expect("the probe found a pseudoconsole")
                                .age_at(now)
                        });
                        // **The registry hears the exit of the child this pane shows** (the note's
                        // §2.3): its credentials are refused from here on, and what its end asks
                        // of the pane is computed once and kept. A child committed exited at its
                        // landing, or one already reported, answers `AlreadyExited` and keeps the
                        // effect it has.
                        if let Some(incarnation) = committed {
                            registry.child_exited(identity, incarnation, exit_cause(code));
                        }
                        let program = leaf.launch_facts().program.clone();
                        let had_output = leaf
                            .shell_life()
                            .pty()
                            .is_some_and(|pty| pty.output_bytes_received() != 0);
                        // **A shell the system ended is not an edit** (B-ENDSESSION ruling 2,
                        // from the first such exit rather than from the question; plan row 191):
                        // the system ends the panes' shells before it asks the window, so this
                        // exit, at any age, keeps its pane with its face and retires nothing —
                        // no pane closes, no tab goes into Recent, nothing is recorded, and the
                        // layout the question then writes is the one the reader left.
                        if ended_by_the_system(code) {
                            if !leaf
                                .shell_life()
                                .pty()
                                .is_some_and(PtySession::output_is_drained)
                            {
                                leaf.shell_exit_draining(elapsed);
                                any_live = true;
                                continue;
                            }
                            let exit = exit_diagnostics::ShellExit::observed(
                                seat.0,
                                code,
                                elapsed,
                                program,
                                tab_id.0,
                                exit_diagnostics::ShellExitDisposition::SystemEndedPaneKept,
                            );
                            leaf.retire_dead_shell();
                            keep_system_ended_face(leaf, had_output)?;
                            exits.push((index, exit));
                            any_live = true;
                            continue;
                        }
                        // **The pane's own child ended by itself** (row 195) — read after the
                        // system's end above, which keeps the record with the pane (row 191's kept
                        // pane: the agent comes back at the next start), and before any birth-death
                        // reading, because a resume that is refused prints its reason and exits at
                        // once, which is that resume's failure and no shell's death. Its record
                        // ends, and a resumed agent's end hands back the shell the pane was.
                        let ended = committed
                            .and_then(|incarnation| registry.take_effect(identity, incarnation))
                            .unwrap_or(bt_workbench::session::ChildEnd::Unchanged);
                        match ended {
                            bt_workbench::session::ChildEnd::Unchanged => {}
                            bt_workbench::session::ChildEnd::Cleared => records_ended = true,
                            bt_workbench::session::ChildEnd::HandBack {
                                profile,
                                cwd,
                                failed,
                            } => {
                                // Said like every other exit (review F6): what the reaper saw end,
                                // that the pane's shell is handed back in its place, and the
                                // session-end probe every exit carries (row 199).
                                exits.push((
                                    index,
                                    exit_diagnostics::ShellExit::observed(
                                        seat.0,
                                        code,
                                        elapsed,
                                        program,
                                        tab_id.0,
                                        exit_diagnostics::ShellExitDisposition::HandedBack,
                                    ),
                                ));
                                hand_backs.push((index, *seat, profile, cwd, failed));
                                any_live = true;
                                continue;
                            }
                        }
                        if let Some(birth_death) = birth_death_disposition(
                            elapsed,
                            had_output,
                            leaf.shell_life()
                                .pty()
                                .is_some_and(PtySession::has_birth_fallback),
                        ) {
                            // The reader closes the ring only after it has handed over the last
                            // byte. Wait for that fact and for this turn's drain before deciding
                            // that a birth death was silent or appending its face after output.
                            if !leaf
                                .shell_life()
                                .pty()
                                .is_some_and(PtySession::output_is_drained)
                            {
                                leaf.shell_exit_draining(elapsed);
                                any_live = true;
                                continue;
                            }
                            let fallback = (birth_death == BirthDeathDisposition::FallBack)
                                .then(|| leaf.take_pty_birth_fallback())
                                .flatten();
                            let mut exit = exit_diagnostics::ShellExit::observed(
                                seat.0,
                                code,
                                elapsed,
                                program,
                                tab_id.0,
                                exit_diagnostics::ShellExitDisposition::BirthDeathPaneKept,
                            );
                            leaf.retire_dead_shell();
                            // **The last resort is a new child of this session** (the note's §2.4):
                            // reserved first, so it is told its own capability and never the dead
                            // child's. A session that may not have one now keeps its face.
                            let wake = leaf.leaf_wake().as_ref().map(|wake| wake.output());
                            let reserved =
                                fallback.filter(|_| wake.is_some()).and_then(|fallback| {
                                    reserve_fallback(
                                        crate::attention_wire::endpoint_name(),
                                        registry,
                                        identity,
                                        crate::LeafId {
                                            tab: tab_id,
                                            seat: *seat,
                                        },
                                    )
                                    .map(|(token, environment)| (fallback, token, environment))
                                });
                            if let Some((fallback, token, environment)) = reserved
                                && let Some(wake) = wake
                            {
                                let why = format!(
                                    "exited with code {} {} ms after its start",
                                    code.map_or_else(|| "none".to_owned(), |code| code.to_string()),
                                    elapsed.as_millis()
                                );
                                let columns = leaf.conpty_grid().columns;
                                let rows = leaf.conpty_grid().rows;
                                let worker_wake = wake.clone();
                                match pty_door::request(
                                    move |_| {
                                        fallback.spawn_last_resort(
                                            columns,
                                            rows,
                                            worker_wake,
                                            why,
                                            environment,
                                        )
                                    },
                                    wake,
                                ) {
                                    Ok(shell) => {
                                        exit.disposition = exit_diagnostics::ShellExitDisposition::BirthDeathFellBack(
                                            bt_pty::LAST_RESORT_SHELL,
                                        );
                                        let pending =
                                            crate::BirthDeathFallback::waiting(leaf, shell, exit);
                                        leaf.shell_falls_back(pending);
                                        *child = crate::PaneChild::Reserved(token);
                                    }
                                    Err(error) => {
                                        let _ = registry.abort_child(token);
                                        keep_birth_death_face(leaf, &exit, false)?;
                                        exit_diagnostics::say_spawn_failure(
                                            seat.0,
                                            Some(Path::new(bt_pty::LAST_RESORT_SHELL)),
                                            &error.to_string(),
                                            diagnostics::note,
                                        );
                                        exits.push((index, exit));
                                    }
                                }
                            } else {
                                keep_birth_death_face(leaf, &exit, had_output)?;
                                exits.push((index, exit));
                            }
                            any_live = true;
                            continue;
                        }
                        if index == active {
                            active_exited_panes.push(*seat);
                        }
                        if leaf.shell_exited(elapsed) {
                            exits.push((
                                index,
                                exit_diagnostics::ShellExit::observed(
                                    seat.0,
                                    code,
                                    elapsed,
                                    program,
                                    tab_id.0,
                                    exit_diagnostics::ShellExitDisposition::TabKept,
                                ),
                            ));
                        }
                    }
                }
            }
            if tab_has_ended(any_pty, any_live) {
                exited.push(index);
            }
        }
        // Which panes of the active tab died: those are the ones that can be closed as panes,
        // because `close_pane` re-solves the tab the user is looking at. Never close the last one
        // here: an empty tab is not a state, and `close_pane` routes that case to `close_tab` on
        // its own.
        let active_retires_panes = self.window.tabs[active].sessions.len()
            > active_exited_panes.len()
            && !active_exited_panes.is_empty();
        if active_retires_panes {
            exited.retain(|index| *index != active);
        }
        // Only the ones whose close is nothing to ask: a tab that still holds an
        // unsaved preview waits for the reader, and the question is never put
        // from here (ticket 58).
        if records_ended {
            self.mark_session_dirty(now);
        }
        for (index, seat, profile, cwd, failed) in hand_backs {
            self.hand_back_shell(
                index,
                seat,
                profile,
                std::path::PathBuf::from(cwd),
                failed.map(crate::agent_resume::CouldNotResume::of),
            )?;
        }
        let ended = exited.clone();
        let exited = exited_tabs_the_loop_may_close(
            &self.window.dirty_gate,
            &self.window.tabs,
            self.window.active_tab,
            exited,
        );
        // **And the ones whose wait for saves on their way ran out** (S-6b): no
        // question can be asked of a tab that closes itself, so each closes with
        // its pool let go, and its late answers reach the sink.
        let ran_out = self.window.exited_tab_waits.ran_out(
            &self.window.dirty_gate,
            &self.window.tabs,
            self.window.active_tab,
            &ended,
            &exited,
            now,
        );
        for &index in &ran_out {
            self.window.tabs[index].preview_pool.clear();
        }
        let mut exited = exited;
        exited.extend(ran_out);
        exited.sort_unstable();
        let retired_tabs: BTreeSet<_> = exited.iter().copied().collect();
        settle_exit_dispositions(&mut exits, &retired_tabs, active, active_retires_panes);
        exit_diagnostics::say_shell_exits(exits.iter().map(|(_, exit)| exit), |line| {
            diagnostics::note(line);
        });
        if active_retires_panes {
            for seat in active_exited_panes {
                self.close_pane(seat)?;
            }
        }
        for index in exited.into_iter().rev() {
            // **The window's only tab asks the window's close as the shells' exit**, a road the
            // message itself carries (0.4.10 plan row 103), so the close line says why.
            if self.window.tabs.len() == 1 && index == 0 {
                self.close_tab_by(index, bt_platform::close_road::OwnCloseRoad::ShellsExited)?;
                break;
            }
            self.close_tab(index)?;
        }
        Ok(())
    }

    /// The second arm of [`Self::open_address_here`]: **a tab with no page gets
    /// one, empty, and the caret lands in its address.**
    ///
    /// The page is the host's own blank ([`webnav::Mint::Blank`]) and it goes
    /// out through [`Self::open_minted_page`], which is the door every navigation
    /// this window starts passes — a URL this build wrote itself gets no more
    /// trust than one a person typed (`plan.md` §3). Where it lands is the
    /// preview landing rule's answer and not a new one, because a page arriving
    /// in a tab is a page arriving in a tab however it was asked for.
    ///
    /// **The field opens empty and nothing arranges that.** `about:blank` is
    /// this host's scaffolding, and `WebSeat`'s `SourceChanged` already refuses
    /// to put it in the head — so the address the field is seeded from is the
    /// empty string, which is what a person who has not typed an address has.
    pub(crate) fn mint_a_blank_page_and_open_its_address(&mut self) -> Result<()> {
        // Read before the page lands, because landing is what destroys both
        // facts: the pane it takes over stops showing what it was showing, and a
        // pane that did not exist a moment ago is indistinguishable afterwards
        // from one that did.
        let landing = self.seats.landing_preview();
        let was_showing = landing.and_then(|seat| {
            self.preview_pane(self.preview_here(seat))
                .and_then(|pane| pane.source().cloned())
        });
        let back = blank_page_return(landing.is_some(), was_showing);
        self.open_minted_page(webnav::Mint::Blank)?;
        // The seat the landing rule chose, asked again rather than remembered
        // from above: `open_minted_page` is allowed to decline (no pane could be
        // opened), and a receipt for a page that was never made would be a door
        // with nothing behind it. Asked *again* and not reused from `landing`,
        // because `landing` is `None` in exactly the case a pane was minted.
        let Some(seat) = self.page_on_the_landing_pane() else {
            return Ok(());
        };
        let leaf = self.leaf_here(seat);
        self.window.blank_page = Some(BlankPage { leaf, back });
        self.open_web_address_on(leaf)
    }

    /// **The blank page was never given an address, so it goes** (§7.7 ⑨,
    /// recommended by Claude and open to being overruled).
    ///
    /// Opening a door is a gesture, and a gesture that cannot be abandoned is a
    /// gesture that costs something to try. Escape and a click away close the
    /// field; this is what they leave behind, which is the tab exactly as it was
    /// before the chord.
    ///
    /// **What "never given an address" means is not this function's opinion.**
    /// [`webhost::WebSeat::identity`] is `WebMachine::recoverable_url`, the one
    /// field a *successful* navigation writes, and the two lines that write it
    /// name `about:blank` in order to refuse it. So a page that has been
    /// somewhere — including somewhere that failed and left a card standing on
    /// the seat — is a page, and this leaves it alone.
    fn withdraw_a_blank_page(&mut self, leaf: LeafId) -> Result<()> {
        if self.window.blank_page.as_ref().map(|door| door.leaf) != Some(leaf) {
            return Ok(());
        }
        let went_somewhere = self
            .window
            .web
            .get(&leaf)
            .is_none_or(|web| web.identity().is_some());
        // **Only on this page's own tab.** The two verbs below name a pane
        // through the tab in front — a seat number is unique inside a tab and
        // nowhere else — and stepping to another tab with the field still open
        // is stepping away from the gesture. The receipt is spent either way:
        // the field it belonged to is gone, and a blank page nobody withdrew is
        // a page like any other, with an address bar of its own to type into.
        if went_somewhere || leaf.tab != self.id {
            self.window.blank_page = None;
            return Ok(());
        }
        let back = self
            .window
            .blank_page
            .take()
            .expect("the door was there one line ago")
            .back;
        // The engine goes first and by the call the orphan sweep already makes
        // ([`Self::advance_web_page`]): whatever the pane becomes below, it
        // stops being a page here, in this turn, rather than a tick later.
        let window = &mut *self.window;
        let outcomes = window
            .web
            .get_mut(&leaf)
            .map(|web| web.close(&window.compositor))
            .unwrap_or_default();
        self.apply_web_outcomes(leaf, outcomes)?;
        let surface = PreviewSurface::Seat(leaf);
        match back {
            // `close_pane` and not a bare `close_seat`: it is the one verb for a
            // leaf leaving a tree, and the pane this door minted leaves exactly
            // as the `×` on its head would make it leave.
            BlankPageReturn::TakeThePane => self.close_pane(leaf.seat),
            // The document lane's own door, so the caret and the scroll the pane
            // filed on its way out are the ones it comes back to.
            BlankPageReturn::PutTheDocumentBack(source) => {
                let Some(name) = self
                    .preview_pool
                    .get(&source)
                    .map(|buffer| buffer.name().to_owned())
                else {
                    return Ok(());
                };
                self.land_preview_source_on(surface, source, name)
            }
            // An empty preview pane is what was there, so an empty preview pane
            // is what is left.
            BlankPageReturn::LeaveThePaneEmpty => Ok(()),
        }
    }

    /// **The door was walked through, so there is nothing to take back.**
    ///
    /// Its own name rather than a `= None` at three call sites, because the three
    /// are one sentence — this seat has been asked to go somewhere — and a
    /// receipt left lying about is a page that would be withdrawn by the *next*
    /// field to close over the same seat number.
    pub(in crate::runtime) fn forget_a_blank_page(&mut self, leaf: LeafId) {
        if self.window.blank_page.as_ref().map(|door| door.leaf) == Some(leaf) {
            self.window.blank_page = None;
        }
    }

    /// **Issue one navigation the host itself minted** — step 3 and step 4 of
    /// [`Self::open_preview_web_file`], and the one door a minted target leaves
    /// by.
    fn open_minted_page(&mut self, mint: webnav::Mint) -> Result<()> {
        let Some(url) = self.gated_minted_target(&mint) else {
            return Ok(());
        };
        self.open_web_page_with(&url, mint)
    }

    /// K114/K115 — hold the grabbed tab under the pointer and answer with how far
    /// it now sits from its own slot.
    ///
    /// One axis, because a tab run has one: the tab travels along it and does not
    /// move across it at all — `x` in the strip, `y` in the rail (mock-up's
    /// `trackGrabbed`, 6646-6665). Clamped to the run's own viewport, so the tab
    /// you are holding cannot be carried out over the caption buttons, off the
    /// window's left edge, or past the rail's head or foot.
    fn track_grabbed(&self, position: PhysicalPosition<f64>) -> Option<f32> {
        let drag = self.held_drag()?;
        let (tab, carry) = (drag.tab()?, drag.tab_carry()?);
        let index = self
            .window
            .tabs
            .iter()
            .position(|candidate| candidate.id == tab)?;
        let run = self.tab_run(Instant::now())?;
        Some(grabbed_offset(
            run.start(index)?,
            run.extent(index)?,
            run.viewport,
            run.pos(position.x, position.y) - carry.grab,
        ))
    }

    /// **M147 for §7.1.1's second tab-strip verb** — whether `target` can
    /// actually take this payload.
    ///
    /// [`Runtime::pane_adopt_fits`]'s counterpart, and it is a different
    /// computation for the same reason the commits are: a pane joins a tree at
    /// its rim through [`seats::Seats::plan_drop`], while a row goes through the
    /// tab's own content doors — which either **reuse a pane that is already
    /// there** or mint one by their own edit ([`seats::Seats::add_preview`]'s
    /// `LandPreview`, [`seats::Seats::add_files_pane`]'s leading rim). Asking
    /// `plan_drop` about a rim would be asking a question about a world the
    /// gesture is not in.
    ///
    /// So the promise is the *same edit the release will run*, on a copy of that
    /// tab's tree: `Seats` is cheap to clone, both edits leave the tree untouched
    /// when they refuse, and the copy is dropped on the spot. One tree walk per
    /// pointer move, on a tree of a few leaves, and only while a row is actually
    /// resting on a tab.
    ///
    /// A file's reuse always fits and [`seats::Seats::add_preview`] answers it
    /// first: a tab that already has an unlocked preview pane moves no rectangle
    /// at all. A folder has no reuse — §7.1.1's folder verb on a strip entry is
    /// the space one, so the column is always a new pane and always has to fit.
    fn row_adopt_fits(&self, kind: RowPayloadKind, target: TabId) -> bool {
        let Some(into) = self.tab_state(target) else {
            return false;
        };
        let mut probe = into.seats.clone();
        let metrics = self.seat_metrics();
        match kind {
            RowPayloadKind::File => probe.add_preview(&metrics).is_some(),
            RowPayloadKind::Folder => probe.add_files_pane(&metrics, None).is_some(),
        }
    }

    /// Where every slot begins on the run's own axis, in list order — the left
    /// edges of the strip, the top edges of the rail.
    ///
    /// This is what the FLIP deltas are struck from, and it is why they needed no
    /// axis of their own: a displacement is one number, and the tween that runs
    /// it down to nothing never asked which direction it pointed in.
    fn slot_starts(&self, now: Instant) -> Vec<f32> {
        self.tab_run(now)
            .map(|run| {
                (0..run.slots.len())
                    .filter_map(|index| run.start(index))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Put the carried thing back in the slot the drag began in — the FLIP home
    /// J119 and J120 share.
    ///
    /// A pane has no slot to return to and no offset to run down: it never left.
    /// The tree was untouched for the whole gesture (see
    /// [`Runtime::begin_pane_drag`]), so "back where it started" is where it
    /// already is, and the honest implementation of going home is to do nothing.
    /// That is not a gap — it is the reason a pane drag is safe to abandon at any
    /// moment.
    pub(crate) fn settle_home(&mut self, drag: &Drag) {
        let (Some(tab), Some(carry)) = (drag.tab(), drag.tab_carry()) else {
            return;
        };
        let Some(index) = self
            .window
            .tabs
            .iter()
            .position(|candidate| candidate.id == tab)
        else {
            return;
        };
        let now = Instant::now();
        let motion = self.app.motion;
        // Hand the settle the offset first, so the slide home starts where the
        // hand left the tab and the slot change below composes onto it.
        self.window.tabs[index]
            .flip
            .displace(carry.offset, now, motion);
        let pinned = self
            .window
            .tabs
            .iter()
            .map(|tab| tab.pinned)
            .collect::<Vec<_>>();
        // F57 again, and it has to be re-applied rather than trusted: between the
        // drag starting and it ending, a pinned tab may have been reaped, which
        // shifts every index after it by one.
        let to = partition_clamped(&pinned, index, carry.origin.min(pinned.len() - 1));
        self.move_tab_with_flip(index, to, now, None);
    }

    /// Pin or unpin, and put the strip back in order.
    ///
    /// The enforcement itself is [`settle_pin_partition`]'s, which is what makes
    /// "one enforcer instead of one per caller" true rather than merely claimed:
    /// this used to normalize inline, and an inline copy is only the enforcer for
    /// the one path it sits on. It was not the only path — N160① flips a pin too
    /// (see [`absorb_tab_sessions`]) — and the invariant broke on the path that
    /// had no copy.
    pub(crate) fn toggle_pin(&mut self, index: usize) -> Result<()> {
        if index >= self.window.tabs.len() {
            return Ok(());
        }
        self.window.tabs[index].pinned = !self.window.tabs[index].pinned;
        settle_pin_partition(&mut self.window.tabs, &mut self.window.active_tab);
        self.reveal_tab(self.window.active_tab);
        self.refresh_chrome();
        self.mark_session_dirty(Instant::now());
        self.present_chrome_change()
    }
}

pub(crate) fn closing_this_pane_closes_the_tab(panes: usize) -> bool {
    panes <= 1
}

/// **Stand a pane up as a tab of its own, carrying its shell across.**
///
/// The half N157's tear-out and N161's ejection have in common, and they have all
/// of it in common except *why* the pane left and what the new tab's pin says. So
/// it is written once and both callers hand it a [`Seat`] that is already out of
/// `from`'s tree, or about to be.
///
/// **The session travels; it is never killed and never respawned.** The
/// [`crate::ShellSession`] is *moved* out of `from.sessions` and into the new tab's — the
/// ConPTY, the [`bt_term::DualPlaneSession`], the scrollback, the ledger and the pending
/// resize are the same objects on both sides of the gesture. Spawning a fresh
/// shell in the new tab and shutting the old one down would be a gesture that
/// looks identical and throws the user's work away, and there is no way to tell
/// the two apart from a screenshot.
///
/// It is a `remove` and an `insert` on two different maps with nothing in
/// between, which is what makes "never dropped and never duplicated" a fact about
/// the code rather than a promise about it: the value exists in exactly one map
/// at every point.
///
/// **Every kind of pane brings its own content across** (§7.1.6h). This used to
/// take a `?` on `from.sessions.remove(&seat.id)` and hand over three empty
/// tables beside it, with a note recording that the law for the other two kinds
/// was written and reachable — in [`absorb_tab_sessions`] — and that what was
/// missing was the *gesture*, not the law. The gesture landed, so the law is
/// called from here too and the three tables are filled the same way that
/// function fills them. There is nothing new invented here: a files column keeps
/// its root, its read directories and what it knows about the repository under
/// it; a preview keeps its whole view and the buffer behind it; and the reason
/// in every case is the one the shell wins on, which is that **the pane is
/// moving, not being rebuilt.**
///
/// The pane is re-keyed on the way in, because [`seats::Seats::lone_seat`] mints
/// its ids from 1 and the content has to be filed under the seat it now draws
/// into. `solve` is the caller's, so this verb never touches a `Renderer`: the
/// new tab's rectangles come from the same [`bt_layout::solve`] every other
/// layout comes from (red line L10), handed in by whoever knows the window.
pub(crate) fn pane_into_new_tab(
    from: &mut TabState,
    seat: &bt_layout::Seat,
    id: TabId,
    pinned: bool,
    solve: impl FnOnce(&seats::Seats) -> (SeatLayout, Option<seats::FitOverflow>),
) -> Option<TabState> {
    let (seats, key) = seats::Seats::lone_seat(seat);
    let sessions = from
        .sessions
        .remove(&seat.id)
        .map(|session| BTreeMap::from([(key, session)]))
        .unwrap_or_default();
    let files = from
        .files
        .remove(&seat.id)
        .map(|state| BTreeMap::from([(key, state)]))
        .unwrap_or_default();
    // The two caches behind a column travel with it, re-keyed the same way, and
    // for `absorb_tab_sessions`' reason: dropping them would be correct and
    // visibly worse — a column that merely changed tabs would blink back to
    // "Loading …" and re-run a `git status` to rediscover the repository it is
    // already standing in.
    let file_trees = from
        .file_trees
        .remove(&seat.id)
        .map(|cache| BTreeMap::from([(key, cache)]))
        .unwrap_or_default();
    let git_trees = from
        .git_trees
        .remove(&seat.id)
        .map(|cache| BTreeMap::from([(key, cache)]))
        .unwrap_or_default();
    // And where that Git page was scrolled to, which is a fact about the page
    // rather than about the repository and so has its own table (see
    // [`TabState::git_scroll`]).
    let git_scroll = from
        .git_scroll
        .remove(&seat.id)
        .map(|scroll| BTreeMap::from([(key, scroll)]))
        .unwrap_or_default();
    let mut preview_panes = PreviewPanes::default();
    let mut preview_pool = preview::PreviewPool::default();
    let mut preview_views = PreviewViewStore::default();
    // **The pane's two names, before and after.** The seat number is re-minted
    // from 1 in the tab being born (`seats::Seats::lone_seat`) and the tab is a
    // different tab, so both halves of the address change — which since §7.12 ⓑ
    // is one re-key rather than two tables agreeing to use the same number.
    let was = PreviewSurface::Seat(from.leaf_here(seat.id));
    let now = PreviewSurface::Seat(LeafId { tab: id, seat: key });
    if let Some(pane) = from.preview_panes.remove(was) {
        // **§7.1.3 「pane 拆出/被顶出时携带其当前缓冲(同一对象)」.** The buffer is
        // *taken* out of the source pool rather than copied: a second copy left
        // behind is exactly the fork the one-buffer-per-file law exists to
        // forbid, and an unsaved edit that existed in two places would be an
        // edit the user could lose by saving the wrong one.
        //
        // Where the reader was in it is *copied* rather than moved, and the
        // asymmetry is the difference between content and memory: a view is
        // three numbers about a document, [`PreviewViewStore`]'s own doc keeps
        // entries for buffers that are long gone, and two tabs each remembering
        // where you were in a file is the state `absorb` already describes as
        // ordinary.
        if let Some(source) = pane.source() {
            preview_views.remember(source, from.preview_views.restore(source));
            if let Some(buffer) = from.preview_pool.take(source) {
                preview_pool.insert(buffer);
            }
        }
        // "若是原 tab 最后一个预览 pane 则整池随行" — the rest of the history goes
        // with it when nothing is left to reach it from. Asked of the tree
        // *after* the seat has left it, which is what `seats` being built at the
        // top of this function buys: a pool stranded on a tab with no preview
        // pane is a set of unsaved buffers with no door onto them.
        if from.seats.preview_seats().is_empty() {
            preview_pool.merge_from(std::mem::take(&mut from.preview_pool));
            preview_views.absorb(std::mem::take(&mut from.preview_views));
        }
        *preview_panes.entry(now) = pane;
    }
    let graph_view = from
        .git_graph_view
        .remove(&was)
        .map(|view| BTreeMap::from([(now, view)]))
        .unwrap_or_default();
    from.refocus_after_losing(seat.id);
    let (seat_layout, seat_overflow) = solve(&seats);
    let mut tab = assemble_tab_state(
        id,
        sessions,
        files,
        preview_pool,
        preview_panes,
        graph_view,
        key,
        TabSeed {
            // The profile is not stated here any more, and its absence is the
            // point: it rides on the [`ShellSession`] being moved, so the new tab
            // is the same kind of shell as the pane because it *is* the pane. It
            // used to be copied off `from.profile` — the tab the pane was
            // leaving — which was right only while every pane of a tab was the
            // same shell.
            //
            // The name belonged to the tab, not to the pane. A tear-out that
            // carried "build" across would name a room after the house.
            manual_name: None,
            // A pane torn into a tab of its own takes the account's environment from here on.
            carried_environment: None,
            pinned,
        },
        seats,
        seat_layout,
        seat_overflow,
    );
    // The four transient tables [`assemble_tab_state`] starts empty, filled in
    // after the fact because they are *caches* rather than the content the
    // constructor is total over: a tab born without them is a correct tab that
    // has to read the disk again, which is exactly the flicker they exist to
    // prevent. Adding four more arguments to a function whose whole argument is
    // that its literal lives once would be the worse trade.
    tab.file_trees = file_trees;
    tab.git_trees = git_trees;
    tab.git_scroll = git_scroll;
    tab.preview_views = preview_views;
    // The pane is a different leaf now, so everything it had out with a worker
    // is addressed to a leaf that has gone — see [`forget_work_in_flight_for_seat`].
    forget_work_in_flight_for_seat(&mut tab, key);
    debug_assert!(
        from.sessions_match_terminals(),
        "item 6: the tab a pane left still matches its own tree"
    );
    debug_assert!(
        from.files_match_files_seats(),
        "A3: and so do its files columns"
    );
    Some(tab)
}

/// **Everything one seat's content plane holds, moved into another tab under the
/// id it now answers to.**
///
/// The body of [`absorb_tab_sessions`]' loop, lifted out when §7.1.6k gave a
/// *single* pane the same journey a merged tab's whole fleet takes. Two callers,
/// one sentence — "the pane is moving, not being rebuilt" — and the whole point
/// of writing it once is that a table added to one of them cannot be forgotten
/// by the other. The seven tables below are the seven a pane can be holding:
/// its shell, its folder, the directories it had read, what it knew about the
/// repository under it, where that Git page was scrolled, its commit graph, and
/// its whole preview view.
///
/// **Nothing is killed and nothing is respawned.** Each table is a `remove` and
/// an `insert` with nothing in between, which is what makes "never dropped and
/// never duplicated" a fact about the code rather than a promise about it: the
/// value exists in exactly one map at every point.
///
/// `watched` is whether the tab it is arriving in is the one on screen. A merge
/// always is (N159 — the arriving members owe no unread claim, because you are
/// looking at them), and a pane handed to a background tab is not: its shell may
/// have been mid-sentence when it moved, and answering a claim nobody has seen
/// would be the window saying "you have read this" on the user's behalf.
fn move_seat_content(
    source: &mut TabState,
    target: &mut TabState,
    was: SeatId,
    now: SeatId,
    watched: bool,
) {
    if let Some(mut leaf) = source.sessions.remove(&was) {
        if watched {
            mark_leaf_seen(&mut leaf.session);
        }
        let displaced = target.sessions.insert(now, leaf);
        debug_assert!(
            displaced.is_none(),
            "{now:?} was already running a shell: the renumbering collided"
        );
    }
    // A files column crossing into another tab keeps what it was looking
    // at, for the same reason the shell beside it keeps its scrollback: the
    // pane is *moving*, not being rebuilt. Re-keyed on the way in because
    // the arriving tree renumbers its seats, which is the whole of why
    // `arrived` is a list of pairs rather than a list of ids.
    if let Some(state) = source.files.remove(&was) {
        let displaced = target.files.insert(now, state);
        debug_assert!(
            displaced.is_none(),
            "{now:?} was already showing a folder: the renumbering collided"
        );
    }
    // The directories it had already read travel with it, re-keyed the same
    // way. Dropping them would be correct but visibly worse: a column that
    // merely changed tabs would blink back to "Loading…" and re-read every
    // open folder, which is the same "the pane is moving, not being rebuilt"
    // argument the scrollback beside it wins on.
    if let Some(cache) = source.file_trees.remove(&was) {
        target.file_trees.insert(now, cache);
    }
    // And what it had learned about the repository under it, for the same
    // reason and re-keyed the same way: a column that changed tabs is looking
    // at the same folder, so it is looking at the same repository, and making
    // it re-run a `git status` to find that out would blank the Git page of a
    // pane that merely moved.
    if let Some(cache) = source.git_trees.remove(&was) {
        target.git_trees.insert(now, cache);
    }
    // And where that Git page was scrolled to, which is a fact about the page
    // rather than about the repository and so has its own table (see
    // [`TabState::git_scroll`]). It travelled with a tear-out from the day
    // `pane_into_new_tab` was written and did not travel with a merge, which was
    // an omission in one of the two rather than a distinction between them:
    // both are the same pane moving house.
    if let Some(scroll) = source.git_scroll.remove(&was) {
        target.git_scroll.insert(now, scroll);
    }
    // **Both halves of the address change, and both are in the key.** The seat
    // is renumbered by the arriving tree and the tab is a different tab, so
    // since §7.12 ⓑ the re-key says so rather than leaving the tab half to be
    // inferred from which map the entry happens to be sitting in.
    let left = PreviewSurface::Seat(source.leaf_here(was));
    let arrived = PreviewSurface::Seat(target.leaf_here(now));
    if let Some(view) = source.git_graph_view.remove(&left) {
        target.git_graph_view.insert(arrived, view);
    }
    // **P126/§7.1.3 「pane 拆出/被顶出时携带其当前缓冲(同一对象)」 — the whole
    // view crosses with the seat, re-keyed the same way.**
    //
    // This used to carry the picture and nothing else, on the argument that
    // "a document is a buffer, and buffers live in the tab's pool which does
    // not migrate". The second half of that sentence was the gap, not the
    // reason: §7.1.3 rules that the pool migrates too, and the pool half of
    // this gesture is the caller's. With it done, a preview pane changing tabs
    // arrives holding what it held — which buffer, how far that body is
    // scrolled, where the caret sits in it, whether markdown is being read as
    // source or as page — for the same reason the shell beside it keeps its
    // scrollback and the files column keeps its open folders: **the pane is
    // moving, not being rebuilt.**
    //
    // **And the buffer itself travels, which is the half this used to leave
    // behind** (user ruling 2026-08-29, defect #187). The pane names its
    // document by [`preview::PreviewSource`] and the *document* lives in the
    // tab's pool, so a view moved into a pool that has never heard of that
    // source is a pane pointing at nothing — which on the glass is the empty
    // state, "点击带虚线下划线的路径,即可在此预览", with the reader's file and
    // any unsaved edit in it left in the tab behind. The pool half was written
    // once, in [`pane_into_new_tab`], and reasoned about here only as the
    // *whole-pool* rule below ("若是原 tab 最后一个预览 pane 则整池随行") —
    // which is a rule about the buffers **nobody is looking at**. The one the
    // traveller is showing is not one of those, and it is the only one whose
    // absence is visible immediately.
    //
    // Taken rather than copied, for `pane_into_new_tab`'s reason: a second copy
    // left behind is the fork the one-buffer-per-file law forbids, and an
    // unsaved edit that existed in two places would be an edit a save could
    // lose. Merged rather than inserted on the way in, because the target may
    // already hold a buffer for the same file — that is [`preview::PreviewPool::
    // merge_buffer`]'s law (dirty wins, a tie stays with the incumbent), and it
    // is the same law a whole pool arriving is merged under.
    //
    // The **eviction** rule needs nothing said here: `insert`/`merge_buffer` do
    // not evict, and `open`'s cap spares every source some pane is displaying,
    // so the buffer that has just moved in cannot be the one a later browse
    // throws out.
    //
    // Where the reader was in it is *copied* rather than moved — the asymmetry
    // [`pane_into_new_tab`] states: a view is three numbers about a document and
    // two tabs each remembering where you were in a file is ordinary. The
    // pane's own live scroll is on the [`PreviewPane`] above and travels with
    // it; this is the memory a *future* opening of that file in either tab
    // reads.
    if let Some(pane) = source.preview_panes.remove(left) {
        if let Some(showing) = pane.source() {
            let view = source.preview_views.restore(showing);
            target.preview_views.remember(showing, view);
            if let Some(buffer) = source.preview_pool.take(showing) {
                target.preview_pool.merge_buffer(buffer);
            }
        }
        *target.preview_panes.entry(arrived) = pane;
    }
    forget_work_in_flight_for_seat(target, now);
}

/// **A pane that has just been given a new address gives up on the answers owed
/// to its old one** (F1b; `plan.md` v4 增补 ②, `codex-final.md` §2's "pane 升格
/// 换号的活性仍缺一半").
///
/// Every question this pane put to a worker travels as a [`LeafId`] — its tab
/// and its seat — and both change when it is promoted into a tab of its own or
/// moved into another one. **Safety** is already had, and had by construction:
/// the tab it left no longer has that seat, so an answer addressed to the old
/// leaf finds nothing and is dropped. The v3 draft stopped there, on the ground
/// that "the old address fails to match once the source tab dies" — but the
/// source tab does not die. A pane is only promotable out of a tab that has
/// another one, so the tab it left is still open, still drawing, and the answers
/// it drops are silently gone.
///
/// **Liveness** is this. Three ledgers say "already asked" and all three travel
/// with the pane — a `Pending` directory node, a claimed head read, and a
/// session's own in-flight sets — so each of them would go on suppressing the
/// question that would have been re-asked, for the rest of the session. Cleared
/// here, at the one moment the address changes, they let the ordinary per-frame
/// asking ask again under the leaf the pane now is.
///
/// **The pane's repository cache is not among them.** Its questions are owed to
/// the cache's own identity ([`crate::git::GitCacheId`]), never to the leaf, so they
/// reach it under the leaf it lands under and its dimmed rows and its running
/// checkout stay held until git's receipt says otherwise.
///
/// **The seat given here is the one it landed under**, never the one it left:
/// the whole point is to reach the tables *after* they have been re-keyed.
fn forget_work_in_flight_for_seat(tab: &mut TabState, seat: SeatId) {
    if let Some(TerminalPane { session: leaf, .. }) = tab.sessions.get_mut(&seat) {
        leaf.model_forget_work_in_flight();
    }
    if let Some(cache) = tab.file_trees.get_mut(&seat) {
        cache.forget_pending();
    }
    // A preview pane's question is held by the *buffer* it is showing, which is
    // the tab's and not the pane's (§7.1.3) — so it is reached through the pane,
    // and only the one this seat is looking at.
    if let Some(source) = tab
        .preview_panes
        .get(tab.preview_here(seat))
        .and_then(|pane| pane.source().cloned())
        && let Some(buffer) = tab.preview_pool.get_mut(&source)
    {
        buffer.forget_head_read();
    }
}

/// **§7.1.6k (user ruling, 2026-08-20) — move one pane into another tab, at the
/// place the gesture aimed at.**
///
/// A free function over two [`TabState`]s for the reason [`super::panes::tear_pane_into_tab`]
/// and [`absorb_tab_into_layout`] are: everything this gesture *decides* is a
/// fact about two tabs, and the only thing the window contributes is the solved
/// rectangles and the strip surgery. Those are arguments here.
///
/// **One body for two doors, since §7.1.6k′ (user ruling 2026-08-23).** The tab
/// list's door aims at the end of the target's tree; the stage's door aims at
/// whatever zone the pointer was in when the hand opened. Those differ in the
/// [`seats::LayoutAim`] and in **nothing else** — the same pluck, the same
/// renumbering, the same seven tables of content, the same emptied-tab rule —
/// so the aim is a parameter and not a second copy of this function. It arrives
/// on [`PaneArrival`] with the two facts a plan is judged against.
///
/// **The end of the tree is a rim drop and not a split of some pane**, which is
/// [`seats::Seats::add_files_pane`]'s own argument read for a different kind of
/// leaf: however many panes the target already holds, "append" means beside all
/// of them, and only the root has an edge that means that (G82/G83). Which side
/// is the end is [`crate::trailing_edge`]'s, off the window's `Split direction`. That
/// is the tab list's door; the stage's says which pane and which side outright.
///
/// **A centre evicts, and the eviction is this function's** (N161). An arriving
/// *subtree* takes the target pane's slot, so the target pane leaves for the
/// strip as a tab of its own — [`pane_into_new_tab`], the very call
/// [`absorb_tab_into_layout`] makes for a merging tab, with the host's pin
/// (N160②). It is done here rather than by the window because it is a fact about
/// the two trees; what the window does with the tab that comes back is the
/// window's.
///
/// **The tree the pane is leaving.** Two shapes, and the second is not a refusal:
///
/// * More than one pane stays behind, so the leaf leaves by `close_seat` — its
///   sibling promoted and the run re-balanced, exactly as a close does (G79/G80).
/// * It was the tab's **last** pane, and `close_seat` refuses to empty a tree
///   (G84). The ruling that covers it already exists and is not "refuse": *"关最
///   后一个座位 = 关 tab"* ([`closing_this_pane_closes_the_tab`]). So the tree is
///   left exactly as it is and the answer says `source_emptied`, because the tab
///   is not losing a pane — it is leaving. The window takes its strip entry out
///   the way [`Runtime::absorb_tab`] takes an absorbed tab's out, **never**
///   through `close_tab`: the tab did not close, it was emptied by a move, its
///   shell is alive in another tab, and reopening it from Recent would reopen
///   something that is still running.
///
/// `watched` is whether the target is the tab on screen — see
/// [`move_seat_content`].
///
/// `None` when the seat is not in `from`'s tree, when the target's tree cannot
/// take the pane at this aim (H93), or when a centre would evict a pane the
/// strip cannot hold ([`pane_can_become_a_tab`], the third place M147 can act on
/// that one answer). Nothing is mutated on any of those paths: the plan is built
/// and judged before the first edit, so a refusal leaves both tabs exactly as
/// they were and the gesture goes home (J120).
pub(crate) fn pane_into_tab(
    from: &mut TabState,
    into: &mut TabState,
    seat: SeatId,
    arrival: &PaneArrival<'_>,
    watching: Option<TabId>,
    solve: impl Fn(&seats::Seats) -> (SeatLayout, Option<seats::FitOverflow>),
) -> Option<PaneMove> {
    let metrics = arrival.metrics;
    // **Which of the two tabs is the one on screen** — asked of the window's own
    // answer rather than handed in as a bare `bool`, because since B4 there are
    // two journeys here and not one: a pane leaves and a pane arrives, and each
    // of them owes `move_seat_content` the honest answer about the tab it is
    // going *to*. One boolean could only ever be right about one of them.
    let watched = watching == Some(into.id);
    let source_watched = watching == Some(from.id);
    // Cloned before any edit, because after `close_seat` the tree no longer has
    // it to be asked about and everything durable about the pane — its kind, its
    // fixed extent — lives on the `Seat` (§5).
    let travelling = LayoutNode::seat(from.seats.tree().find_seat(seat)?.clone());
    // **B4 — read before the adoption installs a tree that no longer has it.**
    // A centre seats the arriving pane where the target pane stood, so the
    // target pane is the one leaving, and everything durable about it lives on
    // its `Seat` (§5). Every other aim displaces nobody, which is why this is a
    // match on the aim rather than a search of the plan.
    //
    // Since the 2026-08-25 ruling this pane is not *evicted* — it is traded. It
    // goes into the slot the traveller is about to vacate, and there is
    // therefore nothing here to ask `pane_can_become_a_tab` about: it is not
    // becoming a tab, it is standing in a tree that already exists. The question
    // survives one aim further up, in [`Runtime::plan_for`], where a whole *tab*
    // dropped on a centre still evicts.
    let displaced = match arrival.aim {
        seats::LayoutAim::SeatCentre(target) => Some(into.seats.tree().find_seat(target)?.clone()),
        seats::LayoutAim::SeatEdge(..) | seats::LayoutAim::Rim(_) => None,
    };
    let plan = into.seats.plan_drop(
        metrics,
        arrival.viewport,
        arrival.aim,
        seats::DropCargo::Layout(&travelling),
    )?;
    // Judged **before** anything moves. `adopt_drop` asks the same question and
    // answers `None`, but by then the seat would already be out of the tree it
    // came from — a refusal that took the pane with it.
    if !plan.fits() {
        return None;
    }
    // The renumbering's own record. A pane arrives as exactly one leaf, so the
    // single pair in it is the identity it now answers to, derived from the plan
    // rather than re-found in the new tree (N159's argument).
    let &(_, landed) = plan.arrived.first()?;
    // **The traveller leaves its tree, and what happens to the slot it leaves is
    // the whole of B4.**
    //
    // A trade puts the displaced pane straight into that slot, which is why it
    // is a *replace* and not a close followed by an insert: no rectangle moves,
    // no ratio is rewritten, and the tree is never briefly empty — which for a
    // lone pane is the difference between the ruling and G84's refusal. Every
    // other aim displaces nobody, so the slot has nothing to hold and the seat
    // is closed exactly as it always was.
    let source_emptied =
        displaced.is_none() && closing_this_pane_closes_the_tab(from.seats.pane_count());
    let traded = match displaced.as_ref() {
        Some(other) => Some(from.seats.stand_in_pane(metrics, seat, other)?),
        None => {
            if !source_emptied && !from.seats.close_seat(metrics, seat) {
                return None;
            }
            None
        }
    };
    into.seats.adopt_drop(plan)?;
    // **The traveller's content first, and the trade's second.** The order is
    // [`absorb_tab_into_layout`]'s and it matters for the same reason: the
    // arriving pane has to be filed under `landed` before the displaced pane's
    // is taken out from under its old id, so no table is ever holding two
    // entries for one surface.
    move_seat_content(from, into, seat, landed, watched);
    if let (Some(other), Some(stood_in)) = (displaced.as_ref(), traded) {
        move_seat_content(into, from, other.id, stood_in, source_watched);
    }
    // **§7.1.3 「若是原 tab 最后一个预览 pane 则整池随行」, asked of both tabs
    // and asked *after* the trade.**
    //
    // It used to be read off the source alone and computed before the edit,
    // because before B4 only the source could lose its last preview seat. A
    // trade can strand either pool or neither: swap a terminal for a preview and
    // the history has to follow the preview pane into the tab it now lives in,
    // in whichever direction that is. The condition is the same one
    // [`pane_into_new_tab`] asks — nothing is left to reach the pool from — and
    // the destination is the tab that still has a preview pane to reach it with,
    // because a pool with no door onto it is a set of unsaved buffers nobody can
    // find. Both stranded at once means neither tab has a door, and the pool
    // stays where it is rather than being moved somewhere equally unreachable.
    //
    // **A tab the move emptied is stranded whatever its tree still says** (user
    // ruling 2026-08-29, defect #187). The lone-pane path deliberately does not
    // call `close_seat` — G84 refuses to empty a tree, so the seat is left
    // standing in a tab the window is about to take out of the strip — and
    // `preview_seats()` therefore answers with a seat that has already left.
    // Read literally, this rule then said "the source still has a door onto its
    // pool" about a tab with no door, no strip entry and, one line later in
    // [`Runtime::move_pane_across_tabs`], no existence: every buffer in it went
    // out with `absorb_tab_into_strip`. Worse than silent: with the target
    // holding no preview seat of its own the *second* arm fired instead and
    // moved the target's pool **into** the dying tab.
    //
    // Which is also why "both stranded, so leave it where it is" is asked of the
    // target alone once the source is going: leaving something in a tab that is
    // about to be removed is not the cautious answer, it is the destructive one.
    let source_stranded = source_emptied || from.seats.preview_seats().is_empty();
    let target_stranded = !source_emptied && into.seats.preview_seats().is_empty();
    if source_stranded && !target_stranded {
        into.preview_pool
            .merge_from(std::mem::take(&mut from.preview_pool));
        into.preview_views
            .absorb(std::mem::take(&mut from.preview_views));
    } else if target_stranded && !source_stranded {
        from.preview_pool
            .merge_from(std::mem::take(&mut into.preview_pool));
        from.preview_views
            .absorb(std::mem::take(&mut into.preview_views));
    }
    // D43 in the target: `adopt_drop` has already put layout focus on the leaf
    // that landed. The *keyboard* only follows it if a shell came with it —
    // `focused_leaf` may never name a leaf its tab has no session for (I106) —
    // and only when that tab is the one being typed into.
    if watched && into.sessions.contains_key(&landed) {
        into.focused_leaf = landed;
    }
    // And the same sentence for the pane that came the other way, on the same
    // two conditions. Layout focus is already settled — [`Seats::stand_in_pane`]
    // moves it onto the arriving seat exactly when the traveller had it, which
    // is the honest reading of a trade: the slot keeps the focus, whoever is
    // standing in it. The keyboard follows only if that tab is the one being
    // typed into and a shell came with the pane (I106).
    if let Some(stood_in) = traded
        && source_watched
        && from.seats.focus() == stood_in
        && from.sessions.contains_key(&stood_in)
    {
        from.focused_leaf = stood_in;
    }
    if source_emptied {
        debug_assert!(
            from.sessions.is_empty(),
            "T226: the tab this pane emptied is leaving with a shell still filed under it"
        );
    } else {
        from.refocus_after_losing(seat);
        let (layout, overflow) = solve(&from.seats);
        from.seat_layout = layout;
        from.seat_overflow = overflow;
        debug_assert!(
            from.sessions_match_terminals(),
            "item 6: the tab a pane left still matches its own tree"
        );
        debug_assert!(
            from.files_match_files_seats(),
            "A3: and so do its files columns"
        );
    }
    // The target may be a tab nobody is looking at, so it is solved here rather
    // than left to `activate_tab`'s way in: a `TabState` holding a layout for a
    // tree it no longer has is a lie every off-screen reader of it believes —
    // the focus card's thumbnail among them. What is *not* done here is the
    // shell's grid, on N157's own terms: a pane waits for you in the tab it was
    // put in, and a shell told a column count that never reaches the screen has
    // been told the wrong one.
    let (layout, overflow) = solve(&into.seats);
    into.seat_layout = layout;
    into.seat_overflow = overflow;
    debug_assert!(
        into.sessions_match_terminals(),
        "item 6: the tab that took the pane matches its own tree"
    );
    Some(PaneMove {
        landed,
        traded,
        source_emptied,
    })
}

/// **N159/K124 — a tab merged into a pane's layout hands its fleet over.**
///
/// The tree has already been adopted by the time this runs; `commit_layout_drop`
/// installed exactly the plan the preview drew (D4). What is left is everything a
/// tree cannot say, and all of it is about the two *tabs*.
///
/// **The sessions migrate along `arrived`** — [`seats::DropPlan::arrived`], the
/// map the renumbering wrote down. Every shell the source tab held moves into the
/// target under the key its seat now answers to. Nothing is killed and nothing is
/// respawned, for the reason [`pane_into_new_tab`] gives: two gestures that look
/// the same on screen and differ in whether the user's work survives are not
/// interchangeable. A `remove` and an `insert` with nothing in between is what
/// makes that structural.
///
/// **D44, over the top of D43.** `adopt_drop` has already put focus where the
/// accent box was drawn, which is its rule and the right one for a pane arriving
/// at an edge. A whole tab merging in is the one landing D44 speaks about
/// instead: the merged tab keeps *its own* focused leaf, because that is the pane
/// you were working in and the merge did not ask you to stop. Layout focus
/// follows it, and the keyboard follows layout focus when — and only when — that
/// seat now holds a session, since `focused_leaf` may never name a leaf this tab
/// has no shell for. Applied here rather than inside `adopt_drop` because it
/// needs the arriving tab's focus carried across the renumbering and needs to
/// know a session came with it, and `Seats` knows neither.
///
/// **N160① — pin follows content.** A pinned source tab makes the target pinned:
/// the target now holds the thing you asked to have back at launch, and a pin
/// that stayed behind on a tab that no longer exists is a promise nobody can
/// keep. Never the other way — absorbing an unpinned tab does not unpin the tab
/// that absorbed it, because you did not ask for that.
///
/// **N159 — the arrived members owe no unread claim.** They have just become
/// part of the tab on screen, which is the event `mark_seen` answers, so each
/// migrated leaf's ledger is brought up to date and its latches retired. Only the
/// migrated ones: the target's own leaves have whatever claims they had a moment
/// ago and the merge did not answer those.
///
/// **The preview image travels with the Preview seat that brought it.** An image
/// is to a preview seat what a session is to a terminal, so a merge that carried
/// a preview across and left its picture behind would seat an empty frame. It is
/// re-keyed along `arrived` exactly as a files column's tree is, which is what
/// the plural content plane bought: the picture belongs to a *surface*, so the
/// question "does the target already have one" — the tab-level guard this used to
/// need — does not arise.
pub(crate) fn absorb_tab_sessions(
    source: &mut TabState,
    target: &mut TabState,
    arrived: &[(SeatId, SeatId)],
) {
    for (was, now) in arrived {
        // **N159 — every migrated leaf has just become part of the tab on
        // screen**, which is the event `mark_seen` answers, so a merge is always
        // a `watched` move. §7.1.6k's pane drop is the one that is not: a pane
        // handed to a *background* tab has not been seen, and its ledger keeps
        // whatever it was owed.
        move_seat_content(source, target, *was, *now, true);
    }
    // **P121/P122/P127 — the pool travels, and the two pools become one.**
    //
    // A merge takes *every* seat the source had, so its last preview pane is
    // leaving by construction and §7.1.3's "若是原 tab 最后一个预览 pane 则整池
    // 随行" is the whole of the answer here. It is `take`n rather than cloned
    // because that ruling's own argument is about reachability — an orphaned
    // dirty buffer must stay findable *somewhere*, and a second copy left behind
    // on a tab that is about to stop existing is the opposite of somewhere.
    //
    // The arriving buffers meet the target's own under the one-buffer-per-file
    // law ([`preview::PreviewPool::merge_buffer`]): dirty wins, a tie stays with
    // the tab that was already holding it. Panes on either side need no
    // redirecting, because a surface names its buffer by path.
    target
        .preview_pool
        .merge_from(std::mem::take(&mut source.preview_pool));
    // And what those buffers looked like the last time somebody was on them. A
    // pool that arrived without its view memory would put every switch back to a
    // migrated file at the top of the file, which is the "only the picture" bug
    // above in miniature.
    target
        .preview_views
        .absorb(std::mem::take(&mut source.preview_views));
    if let Some((_, now)) = arrived.iter().find(|(was, _)| *was == source.focused_leaf) {
        target.seats.set_focus(*now);
        if target.sessions.contains_key(now) {
            target.focused_leaf = *now;
        }
    }
    target.pinned |= seed::PinMigration::MergedInto.resulting_pin(source.pinned);
    debug_assert!(
        source.sessions.is_empty(),
        "T226: a merge takes the whole fleet, so no empty tab is left holding shells"
    );
    debug_assert!(
        source.files.is_empty(),
        "T226: a merge takes the whole tree, so no empty tab is left holding folders"
    );
    // **Item 6 is asserted at the end of the *gesture*, not here, and the
    // difference is N161.** A merge on its own leaves the target matching its
    // own tree and could say so; a replace does not, and must not be made to.
    // `ReplaceSeat` has already taken the displaced pane out of the tree while
    // its shell is still filed under it, and that shell has nowhere to be until
    // the ejection seats it in a tab of its own — moving the ejection in here to
    // satisfy an assertion would fold two rulings (N159 and N161) into one verb
    // so that a debug build could be quieter. So what this verb asserts is what
    // this verb is responsible for: every Terminal leaf that *arrived* has a
    // shell filed under the id it now answers to. `commit_layout_drop` asserts
    // the whole invariant once both halves have run.
    debug_assert!(
        arrived.iter().all(|(_, now)| {
            match target.seats.tree().find_seat(*now) {
                Some(seat) => {
                    seat.kind != bt_layout::SeatKind::Terminal || target.sessions.contains_key(now)
                }
                None => true,
            }
        }),
        "N159: an arrived Terminal leaf has no shell filed under its new id"
    );
}

/// **A silent birth death's last-resort shell takes its pane on the birth road**
/// (T-SHELL-BIRTH-DEATH). The pane is finished from it exactly as a pane whose own program would
/// not start is ([`finish_leaf_birth`] over a session carrying bt-pty's fallback record): the same
/// banner under the profile that was asked for, the profile, program, place, paste recipient and
/// integration of the shell that started. The decision is the dead shell's own, read back from the
/// pane it was landed on. The record's diagnostics line is not owed here — the birth death's own
/// exit line names the fallback — so it is spent with the landing.
fn land_birth_death_fallback_shell(
    leaf: &mut TerminalPane,
    pty: PtySession,
    landing: ShellLanding,
) -> Result<()> {
    let ShellLanding {
        decision,
        born_grid,
        owed_physical,
        ..
    } = landing;
    let seed = LeafSeed {
        profile: leaf.session.launch_facts().profile.clone(),
        ..LeafSeed::default()
    };
    finish_leaf_birth(leaf, Some(pty), &decision, &seed, None, false)?;
    // The stale spawn record goes before the apply can fail: a fallback that landed but could
    // not be resized is still a landed fallback, not one still pending.
    leaf.session.take_shell_spawn_fallback();
    leaf.session.apply_owed_resize(born_grid, owed_physical)?;
    Ok(())
}

/// **Which panes may become a tab of their own, stated once and asked in two
/// places.**
///
/// The limit that used to live here was `tab_can_host`, and it forbade the wrong
/// thing. It asked whether a *tree* held exactly one terminal leaf, on the
/// argument that a tab is a tree and a shell; U12 made a tab a tree and a
/// **fleet**, so two shells in a tab is now the ordinary case and N159's merge
/// and N161's replace are the gestures that put them there. That guard is gone.
///
/// What replaced it was I106's, narrower and about the **strip**: a `TabState`
/// required a non-empty `sessions` and a `focused_leaf` naming one of them, so a
/// files column or a preview reaching the strip would have been a tab whose
/// terminal has no session — the 2026-07-16 crash. Its own note recorded that
/// this was "a limit, not a ruling": I106 never said such a pane may not leave
/// its tab, it said it must become a **files tab**, and files tabs did not
/// exist.
///
/// **§7.1.6h built them, so the limit is spent.** A files column becomes a tab
/// identified by its folder and a preview one identified by its file; both are
/// nameable, drawable, closable and restorable, and neither holds a shell.
///
/// **`Placeholder` is still refused, and that is why this function is still
/// here** rather than deleting itself the way the old note predicted. A
/// placeholder is a leaf whose `kind` this build did not recognise when it read
/// the session file. A tab made of one could say nothing about itself, be named
/// by nothing and be reopened as nothing — the strip entry equivalent of the
/// silent promotion §1.1 forbids. It stays a *visible* refusal for M147's
/// reason: the strip has no dashed form to wear, so the honest way to say "not
/// this one" is to draw no caret at all.
///
/// Asked where M147 can act on the answer: [`Runtime::tear_out_is_hostable`]
/// declines to offer a tear-out the release could not perform, and
/// [`Runtime::plan_for`] turns down a replace whose ejected pane could not be one.
/// A drop that cannot happen must not be drawn as one that can.
pub(crate) fn pane_can_become_a_tab(kind: bt_layout::SeatKind) -> bool {
    match kind {
        // Every kind a person can deliberately put in a tab. Written out rather
        // than as a `_` arm so that a fifth kind has to answer this question on
        // the way in.
        bt_layout::SeatKind::Terminal
        | bt_layout::SeatKind::Files
        | bt_layout::SeatKind::Preview => true,
        bt_layout::SeatKind::Placeholder => false,
    }
}

/// Two distinct entries of one run, both mutable — what a gesture that moves
/// something *between* tabs needs and cannot otherwise have.
///
/// Every verb before U12 stage C touched one tab: `self.tabs[i]`, or the active
/// one through the deref. A merge touches two at once by definition, and the
/// borrow checker is right to refuse two `&mut` out of the same `Vec` on faith.
/// `split_at_mut` is the proof it will accept — the two halves cannot overlap —
/// and stating it once here is what keeps the unpleasantness out of the verbs.
///
/// Panics when the indices are equal or out of range, which are both the caller
/// having asked a question with no answer rather than a case to degrade into: a
/// tab merging with itself is K129's, refused three layers up.
pub(crate) fn two_tabs_mut<T>(items: &mut [T], a: usize, b: usize) -> (&mut T, &mut T) {
    assert_ne!(a, b, "two_tabs_mut needs two different tabs");
    if a < b {
        let (head, tail) = items.split_at_mut(b);
        (&mut head[a], &mut tail[0])
    } else {
        let (head, tail) = items.split_at_mut(a);
        (&mut tail[0], &mut head[b])
    }
}

/// **Which of the tabs whose shells have all exited the loop may close on its
/// own** (ticket 58, coordinator ruling 2026-09-25): those whose close is
/// nothing to ask, in the order given.
///
/// The cleanup asks the gate's own question without putting it. A tab whose
/// close would ask — an unsaved preview beside the dead shell — or that finds
/// another question up is left standing, shell and all: whether its edits go
/// is the reader's turn, taken through the tab's own close, not the loop's.
/// Putting the question from here re-asked every turn after a Cancel, because
/// the shell is still gone on the next one.
pub(crate) fn exited_tabs_the_loop_may_close(
    gate: &restore::DirtyGate,
    tabs: &[TabState],
    active_tab: usize,
    exited: Vec<usize>,
) -> Vec<usize> {
    exited
        .into_iter()
        .filter(|&index| {
            let at_risk =
                dirty_gate_names(tabs, active_tab, &restore::GateRequest::CloseTab(index));
            gate.verdict(&at_risk).proceeds()
        })
        .collect()
}

/// **What a blank page's landing owes back**, read off the pane as it stood
/// *before* the page arrived.
///
/// A free function and not two lines inside the door, because it is the whole of
/// what "the door can be taken back" means and it has to be answerable without a
/// window: the two facts it reads are gone the instant the page lands, and a
/// rule that could only be checked by opening a browser is a rule nobody checks.
pub(crate) fn blank_page_return(
    the_pane_was_already_open: bool,
    was_showing: Option<preview::PreviewSource>,
) -> BlankPageReturn {
    if !the_pane_was_already_open {
        return BlankPageReturn::TakeThePane;
    }
    was_showing.map_or(
        BlankPageReturn::LeaveThePaneEmpty,
        BlankPageReturn::PutTheDocumentBack,
    )
}

/// K115 — how far from its slot a grabbed tab is drawn, given where the hand
/// wants it.
///
/// The strip has one axis, so the tab travels in `x` and the row it lives in does
/// not move at all. `viewport` is the strip's own clip box: a tab held past
/// either end stops at the end rather than being carried out over the caption
/// buttons or off the window's left edge, and the *clamped* position is what the
/// reorder is then judged from — the tab you can see is the tab that decides.
///
/// The upper bound is written as a `max` of the lower one rather than trusted,
/// because a strip narrower than one tab has none: the two bounds cross, and the
/// leading edge is the one that must win.
pub(crate) fn grabbed_offset(
    slot_left: f32,
    tab_width: f32,
    viewport: [f32; 2],
    want_left: f32,
) -> f32 {
    let [view_left, view_right] = viewport;
    want_left.clamp(view_left, (view_right - tab_width).max(view_left)) - slot_left
}

/// **What a tab list offers a pane, stated once** — §7.1.6k's whole decision, as
/// six plain facts and no window.
///
/// The two offers a run makes a pane are read off two different questions about
/// one pointer, and which one is being asked is decided here rather than inside
/// [`Runtime::survey_strip`], for [`super::mouse::landing_for_aim`]'s reason: this is a
/// *ruling*, and a ruling that needs a `Renderer` to state is a ruling no test
/// ever reads back.
///
/// * `offers` — [`seats::PaneOffers`], §7.1.6b′ ②, split in half on 2026-08-23
///   and withdrawn outright on 2026-08-29. Every surface answers
///   [`seats::PaneOffers::BOTH`] today; the two bits stay because the two verbs
///   are still two questions about one pointer and this function still asks
///   them one at a time. It is asked per verb rather than once at the top
///   because a refusal of the *source* is exactly the shape the user threw out.
/// * `over` — the tab whose own rectangle the pointer is standing on
///   ([`seats::TabRun::slot_at`]), and `None` for the run's padding.
/// * `holding` — the tab the pane in the hand lives in.
/// * `showing` — the tab whose layout is on the stage right now, which the
///   spring can have moved away from `holding` at any point in the gesture. It
///   is [`super::mouse::landing_for_aim`]'s own second argument and it is here for the same
///   reason: whether a room is "the one you are standing in" is a fact about
///   the *view*, and a pane is a tab and a seat (K135).
/// * `adopt_fits` — whether that tab's tree can actually take another pane
///   (H93/M147). A tab that lights up under the pointer and then does nothing
///   when the hand opens is the silent refusal M147 forbids, and the strip has
///   no dashed form to wear instead — so it says no by not lighting up. **Not
///   consulted for the pane's own tab**: a pane that is already a leaf of that
///   tree fits in it by standing there, and asking `plan_drop` would be asking
///   whether the tree could hold one *more* — a question about a world that is
///   not the one the gesture is in.
/// * `extract_slot` — the slot a tear-out would take, or `None` when the pane
///   cannot become a tab of its own ([`Runtime::tear_out_is_hostable`]).
///
/// **A refused adopt does not fall through to the tear-out**, and that is a rule
/// rather than an omission. The mock-up's own sentence about the centre zone
/// applies unchanged: a gesture whose meaning depends on arithmetic nobody can
/// see — the same pointer on the same tab meaning "put it in here" in a small
/// window and "make a new tab" in a large one — is worse than a gesture that
/// says no. The pointer is aimed at a room; if the room will not take it, there
/// is nothing there.
pub(crate) fn pane_strip_landing(
    offers: seats::PaneOffers,
    over: Option<TabId>,
    holding: TabId,
    showing: TabId,
    adopt_fits: bool,
    extract_slot: Option<usize>,
) -> Option<DropLanding> {
    // **§7.1.6k″ (user's report 2026-08-24) — your own tab is a room too, from
    // the moment you are no longer standing in it.**
    //
    // The rule this replaces was `tab != holding`, and its stated reason was
    // that the hand-over "would do nothing": appending a pane to the end of the
    // tree it is already in is K135's sentence one surface up. That reason is
    // true at home and **false the instant the spring has moved the stage**. The
    // pane is still filed under `holding`, the stage belongs to somebody else,
    // and the entry the hand is resting on is the only thing on screen that can
    // give the gesture its own tab back. Refusing it is what left the user's
    // drag one-way: out to any tab, never back.
    //
    // So the condition is about the *view* and not about the hand alone. Away
    // from home, `holding`'s entry answers `StripAdopt` like any other entry —
    // which is what arms the spring ([`Runtime::drive_drag`] reads the survey's
    // answer, never the pointer's coordinates), so the way back is the same
    // quarter-second rest as the way out, on the same clock, with no second
    // gesture invented for it.
    //
    // At home the old sentence stands **unchanged**, and now for a reason that
    // is visible rather than merely arithmetic: a landing that means nothing at
    // all would light a tab up and then do nothing when the hand opened, which
    // is the silent refusal M147 forbids. Away from home the landing *does*
    // something you can watch — the stage comes back — so lighting the entry is
    // the truth. The tear-out that pointer has always been offered goes on being
    // offered, and **since 2026-08-29 a card column's own card offers it too**:
    // the column answers `BOTH` now, so a pane rested on the card it lives in
    // while that card is the one on the stage gets the strip's own answer, which
    // is the tear-out at that slot. The silence that used to stand here was ②'s
    // and it went with ② — keeping it would have meant a branch that reads
    // "unless this is a card column", which is the second set of rules ①
    // forbids.
    if let Some(tab) = over
        && (tab != holding || showing != holding)
    {
        return (offers.adopt && (adopt_fits || tab == holding))
            .then_some(DropLanding::StripAdopt { tab });
    }
    // Still no fall-through from a refused adopt, and now not from a refused
    // *offer* either: the paragraph above is about a pointer that named a room,
    // and a room that will not take it leaves nothing there.
    offers
        .extract
        .then_some(extract_slot)
        .flatten()
        .map(|slot| DropLanding::StripExtract { slot })
}

/// **What a tab list offers a row, stated once** — §7.1.1's two tab-strip verbs
/// (user ruling 2026-07-17, landed 2026-08-30), as three plain facts and no
/// window.
///
/// [`pane_strip_landing`]'s sibling and deliberately the same shape: a run
/// answers two questions about one pointer, and which of them is being asked is
/// decided here rather than inside [`Runtime::survey_strip`], for
/// [`super::mouse::landing_for_aim`]'s reason — this is a *ruling*, and a ruling that needs a
/// `Renderer` to state is a ruling no test ever reads back.
///
/// * `over` — the tab whose own rectangle the pointer is standing on
///   ([`seats::TabRun::slot_at`]), and `None` for the run's padding: the gap
///   between two entries and the tail past the last one.
/// * `adopt_fits` — whether that tab can actually take this payload
///   ([`Runtime::row_adopt_fits`]). A tab that lights up under the pointer and
///   then does nothing when the hand opens is the silent refusal M147 forbids,
///   and the strip has no dashed form to wear instead — so it says no by not
///   lighting up.
/// * `slot` — where a new entry would land, already clamped past the pinned
///   partition ([`strip_insert_slot`]), so the caret the reader watches and the
///   slot the release inserts at are one number (N158).
///
/// **A row is never turned away from the padding, and a pane sometimes is.**
/// That asymmetry is a fact about the two payloads rather than an oversight: a
/// pane over the padding has to be able to *leave* the tree it is standing in,
/// and G84 forbids emptying one, so `extract_slot` is an `Option` there. A row
/// leaves nothing behind — it is a path, and the tab it becomes is built out of
/// that path from nothing — so there is no such question to ask.
///
/// **A refused adopt does not fall through to the new tab**, exactly as it does
/// not for a pane, and the argument is the one the mock-up makes about the
/// centre zone: a gesture whose meaning depends on arithmetic nobody can see —
/// the same pointer on the same tab meaning "open it in here" in a large window
/// and "make a new tab" in a small one — is worse than a gesture that says no.
pub(crate) fn row_strip_landing(
    over: Option<TabId>,
    adopt_fits: bool,
    slot: usize,
) -> Option<DropLanding> {
    match over {
        Some(tab) => adopt_fits.then_some(DropLanding::StripAdopt { tab }),
        None => Some(DropLanding::StripExtract { slot }),
    }
}

/// **F57's one enforcement point: put the run back in its partition and keep the
/// active tab naming the tab it named.**
///
/// The two clamps above ([`strip_insert_slot`], [`partition_clamped`]) keep an
/// *arriving* or *moving* tab on its own side of the seam, and they are enough
/// for every gesture that only changes a position. They are not enough for a
/// gesture that changes a **flag**: a tab that becomes pinned where it stands is
/// suddenly a pinned tab behind unpinned ones, and no amount of clamping the
/// other tabs' movements repairs it, because nothing moved.
///
/// There are exactly two such gestures — the pin control ([`Runtime::toggle_pin`])
/// and N160①'s "pin follows content" ([`absorb_tab_sessions`], which ORs the
/// source's pin into a target that keeps its slot) — and until this existed only
/// the first one normalized, inline. That is the whole of the bug this function
/// was written for: a pinned tab dragged onto an unpinned one left the strip
/// reading pinned, unpinned, unpinned, **pinned** — the partition broken at the
/// only place that had no copy of the enforcement.
///
/// Sorted rather than rotated because [`seed::normalize_pins`] is documented
/// stable: both runs keep their relative order, so the repair moves exactly the
/// tab whose flag changed and tells no other tab where to stand.
///
/// The active tab is followed **by identity**. It is stored as a position, and a
/// position means a different tab after a sort — the same reasoning `move_tab_
/// with_flip` gives for adjusting rather than re-deriving, arriving at the
/// opposite mechanism because here the run's *order* changed and not its length.
/// **The strip's half of a merge: the source leaves, the displaced pane arrives,
/// and F57 is settled over what is left.**
///
/// A free function for the reason [`absorb_tab_into_layout`] and
/// [`tear_pane_into_tab`] are: this is where the *list* is edited, and a test
/// that cannot reach it can only re-implement it and then check its own copy.
/// The bug this was split out for lived exactly here — in the two lines between
/// the removal and the insertion, on a list no test had ever held.
///
/// `index` is the departing tab's slot; `ejected` is the pane a `ReplaceSeat`
/// landing turned out of the target, which becomes a tab of its own.
pub(crate) fn absorb_tab_into_strip(
    tabs: &mut Vec<TabState>,
    active_tab: &mut usize,
    index: usize,
    ejected: Option<TabState>,
) {
    tabs.remove(index);
    if index < *active_tab {
        *active_tab -= 1;
    }
    if let Some(ejected) = ejected {
        // L139 — the displaced pane takes the slot the source tab is vacating,
        // clamped behind whatever pinned run the removal has left.
        let pinned = tabs.iter().map(|tab| tab.pinned).collect::<Vec<_>>();
        let slot = strip_insert_slot(index, &pinned);
        tabs.insert(slot, ejected);
        if slot <= *active_tab {
            *active_tab += 1;
        }
    }
    // **N160① changed a flag, so the clamp above cannot be the whole answer.**
    // `absorb_tab_into_layout` may have just pinned the target where it stands,
    // and a target that does not move cannot be put right by a rule about where
    // *other* tabs may land. Unconditional rather than asked only when the pin
    // moved: "is the run still partitioned" is cheaper than the bookkeeping that
    // would decide whether to ask it, and a condition is one more thing that can
    // be wrong on a path added later.
    //
    // After the ejection rather than before, so both of the list's edits are in
    // before the invariant is settled — normalizing between them would put the
    // run right and then insert into the run it had just repaired.
    settle_pin_partition(tabs, active_tab);
}

/// Where Ctrl+Tab and Ctrl+Shift+Tab land, wrapping at both ends.
///
/// A lone tab is already the answer to "next tab", so nothing moves and the
/// window does not flash a re-activation at a key that had nothing to do.
pub(crate) fn stepped_tab(tab_count: usize, active_tab: usize, forward: bool) -> Option<usize> {
    if tab_count < 2 {
        return None;
    }
    let step = if forward { 1 } else { tab_count - 1 };
    Some((active_tab + step) % tab_count)
}

pub(crate) fn tab_close_action(
    tab_count: usize,
    active_tab: usize,
    closing: usize,
) -> TabCloseAction {
    debug_assert!(tab_count > 0 && active_tab < tab_count && closing < tab_count);
    if tab_count == 1 {
        return TabCloseAction::CloseWindow;
    }
    let active_tab = if closing == active_tab {
        closing.min(tab_count - 2)
    } else if closing < active_tab {
        active_tab - 1
    } else {
        active_tab
    };
    TabCloseAction::Keep { active_tab }
}

/// **Where a new tab's shell stands** — the folder somebody named, or the one
/// the pane you were looking at is standing in.
///
/// A free function for [`crate::split_axis`]'s reason: it is the whole of what
/// `New terminal in folder…` promises, and a promise that needs a live window
/// and a ConPTY to state is a promise no test ever reads back.
///
/// **A named place wins outright.** `cwd_for_spawn` answers "where does a tab
/// opened from *this* pane start", which is the right question for the `+` and
/// for every picker row, and the wrong one for a row whose entire content is a
/// folder the user just pointed at in a dialog. Feeding the chosen folder
/// through the inheritance instead would let the pane under the menu overrule
/// the answer — silently, and only on machines where the two profiles' spellings
/// disagree.
///
/// Both branches end in the target profile's own namespace, which is what
/// [`LeafSeed::cwd`] means by contract. The chooser speaks Windows, so a named
/// place is crossed from there; a profile with no name for it inherits nothing
/// rather than a path it cannot read, and starts where a fresh tab of that
/// profile starts — `cwd_for_spawn`'s own rule, not a second one.
///
/// **And the two branches are two kinds of place** (GitHub issue #16): the named one is
/// [`profiles::SeedPlace::Named`] and outranks the profile's own starting place; the one carried
/// from the focused pane is [`profiles::SeedPlace::Carried`] and does not.
pub(crate) fn new_tab_cwd(
    profile: &str,
    place: Option<&Path>,
    source_profile: &str,
    focused: Option<&profiles::SeedPlace>,
) -> Option<profiles::SeedPlace> {
    // **Both profiles are named by id and placed against the table here**, one
    // call before the answer is used. `index_of_id` is the standing rule for an
    // id the table no longer holds — the fallback profile, never the reader's
    // configured default — so a folder crossed for a profile that has been
    // deleted is crossed into the namespace of the shell that is really going to
    // start.
    let (profile, source_profile) = (
        profiles::index_of_id(profile),
        profiles::index_of_id(source_profile),
    );
    match place {
        Some(place) => profiles::translate_cwd(
            profiles::PathNamespace::Windows,
            profiles::paths(profile),
            place,
        )
        .map(profiles::SeedPlace::Named),
        // The source's folder keeps its kind across the crossing: carried for the `+` and a
        // picker row, named for `Duplicate tab` of a pane born in a named folder.
        None => focused.and_then(|focused| {
            profiles::cwd_for_spawn(source_profile, profile, Some(focused.path()))
                .map(|crossed| focused.with_path(crossed))
        }),
    }
}

/// **The seed of every new tab** — the `+`, a picker row, `Duplicate tab`, `New terminal in
/// folder…`, a folder row's `New terminal here`, and a second launch handed over to this one
/// (which is also where a Service and a folder given to the Dock icon land). One function, so
/// `Runtime::new_tab_seeded_from` and the pin on GitHub issue #16 build the same seed.
pub(crate) fn new_tab_leaf_seed(
    profile: &str,
    place: Option<&Path>,
    source_profile: &str,
    source_cwd: Option<&profiles::SeedPlace>,
) -> LeafSeed {
    LeafSeed {
        profile: profile.to_owned(),
        cwd: new_tab_cwd(profile, place, source_profile, source_cwd),
        unknown_profile_id: None,
        card_skip: 0,
        prefill: None,
        carried_environment: None,
        agent: crate::agent_resume::SeedAgent::None,
        saved_session: None,
    }
}

/// **The whole tab-to-tab side of a merge (N159) and of a replace (N161), as one
/// verb — so that the order the two rulings have to be applied in is production
/// code rather than a comment at a call site.**
///
/// [`absorb_tab_sessions`] is N159 alone and [`pane_into_new_tab`] is the
/// ejection alone; what only shows up when they run together is **N160's two
/// halves pulling in opposite directions on the same field**. N160① makes the
/// target pinned because the tab it absorbed was pinned. N160② gives the ejected
/// pane the pin of the tab it was *living under*. Run them in the written order
/// and the ejected pane inherits a pin that arrived a microsecond ago on somebody
/// else's tab — a pane pushed out of an unpinned tab would come back pinned
/// because the tab that displaced it happened to be.
///
/// So the host's pin is read **first**, before N160① can move it, and that
/// ordering lives here where a test can run it. Doing it at the window's call
/// site would have made it the one line of this gesture that nothing could reach.
///
/// Answers the tab the ejected pane became, or `None` for a plain merge — a
/// landing on an edge or a rim displaces nobody, and that absence is L136/L139's
/// distinction rather than a failure.
///
/// The window's own half is what remains: which strip entries these two tabs
/// are, and which slot the ejection takes (L139). See [`Runtime::absorb_tab`].
pub(crate) fn absorb_tab_into_layout(
    source: &mut TabState,
    target: &mut TabState,
    arrived: &[(SeatId, SeatId)],
    displaced: Option<&bt_layout::Seat>,
    ejected_id: TabId,
    solve: impl FnOnce(&seats::Seats) -> (SeatLayout, Option<seats::FitOverflow>),
) -> Option<TabState> {
    let host_pinned = seed::PinMigration::PoppedOut.resulting_pin(target.pinned);
    absorb_tab_sessions(source, target, arrived);
    let ejected =
        displaced.and_then(|seat| pane_into_new_tab(target, seat, ejected_id, host_pinned, solve));
    debug_assert!(
        target.sessions_match_terminals(),
        "item 6: the absorbing tab's shells and its Terminal leaves are the same set"
    );
    ejected
}

/// **Which surface this window is drawing its tab list on** — §7.1.6e″'s one
/// author, and the precedence [`super::profiles::profile_menu_anchor`] walks for the `+`'s box.
///
/// `focus_column` is "the card column is on screen", which is focus mode and
/// nothing else: [`seats::focus_rail_geometry`] answers `Some` for every window
/// wearing [`seats::RailState::focus`], because the column is a fixed width and
/// has no fold of its own. It is taken as a bare fact rather than re-derived
/// here so that the anchor and the owner ask the *same* question of the *same*
/// frame.
pub(crate) fn tab_surface(focus_column: bool, layout: seats::TabLayoutMode) -> TabSurface {
    if focus_column {
        return TabSurface::FocusColumn;
    }
    match layout {
        seats::TabLayoutMode::Vertical => TabSurface::Rail,
        seats::TabLayoutMode::Horizontal => TabSurface::Strip,
    }
}

#[cfg(test)]
#[path = "life_tests.rs"]
mod life_tests;

#[cfg(test)]
#[path = "activity_tests.rs"]
mod activity_tests;

#[cfg(test)]
mod birth_death_tests {
    use super::*;
    use crate::lane::Hold;
    use crate::test_support;
    use std::num::NonZeroU16;
    use std::sync::{Arc, mpsc};

    fn grid(columns: u16, rows: u16) -> crate::GridSize {
        crate::GridSize {
            columns: NonZeroU16::new(columns).expect("nonzero columns"),
            rows: NonZeroU16::new(rows).expect("nonzero rows"),
        }
    }

    fn waking() -> (bt_pty::OutputWake, mpsc::Receiver<()>) {
        let (said, heard) = mpsc::sync_channel(8);
        (
            Arc::new(move || {
                let _ = said.try_send(());
            }),
            heard,
        )
    }

    /// Waits for the birth's wake within the lane suite's patience: both births below are born
    /// at once — the fallback's answer is its `CreateProcess`, the fresh birth's a shell that owes
    /// no history refusal (`test_support::a_quiet_shell`, plan row 167) — so a birth that never
    /// wakes is red by name here and not a hang.
    fn wait_for_answer(shell: &pty_door::ShellBirth, heard: &mpsc::Receiver<()>) {
        while !shell.answered() {
            crate::lane::receive(heard, "the birth's wake");
        }
    }

    fn resize_pending_shell(
        leaf: &mut crate::ShellSession,
        next: crate::GridSize,
        physical: winit::dpi::PhysicalSize<u32>,
    ) {
        let started = Instant::now();
        assert!(
            leaf.propose_size(crate::GridChange {
                next,
                physical,
                observed_at: started,
                on_stage: crate::LeafOnStage::Shown,
                context: "pending shell resize",
                pane: crate::card_trace::Pane::untraced(),
            })
            .expect("the pane reflows")
        );
        let commit = leaf
            .release_due_size(started + crate::WINDOW_RESIZE_QUIET, false)
            .expect("the resize is released")
            .0
            .expect("the child is owed a resize");
        assert!(commit.told_the_child);
    }

    fn disposition(pty: &mut bt_pty::PtySession) -> Option<BirthDeathDisposition> {
        let status = pty
            .try_wait()
            .expect("the fake PTY can be reaped")
            .expect("its child ended");
        assert_eq!(status.exit_code(), 23);
        birth_death_disposition(
            pty.age_at(Instant::now()),
            pty.output_bytes_received() != 0,
            pty.has_birth_fallback(),
        )
    }

    /// MUTATION (observed RED): drop `owed_physical` at the fallback landing and the PTY remains at
    /// its born size; make a silent birth death answer `Keep` and the disposition assertion fails;
    /// drop the record from `BirthFallback::spawn_through` and the landing writes no banner and
    /// keeps the asked-for program; ask the reaper's liveness rule anything but `ShellLife::holds_its_tab`
    /// (whose answer in each phase `every_life_transition_is_one_method_and_no_other` pins), or let
    /// the birth-death arm fall through to the retirement road, and the wiring pin fails.
    /// MUTATION (T-WINDOWS-SHELL-NAMESPACES, observed RED): drop `finish_leaf_birth`'s reset of the
    /// program kind on `bt-pty`'s fallback and the PowerShell that landed keeps the Cygwin kind
    /// and spelling of the program that died.
    #[test]
    fn a_silent_birth_death_falls_back_in_place_and_keeps_every_restored_tab() {
        test_support::on_the_window_thread();
        let mut pty = bt_pty::PtySession::fake_exited(Duration::from_millis(400), 23, b"", true);
        assert_eq!(disposition(&mut pty), Some(BirthDeathDisposition::FallBack));
        let fallback = pty
            .take_birth_fallback()
            .expect("the spawn road retained its one last-resort command");
        let record = bt_pty::ShellFallback {
            requested: fallback.requested().to_os_string(),
            started: bt_pty::LAST_RESORT_SHELL,
            error: "the requested shell exited at birth".to_owned(),
        };
        let banner = crate::fallback_banner(&record, profiles::fallback_profile_id());
        assert!(banner.contains("failed to start"), "{banner:?}");
        // Declared before the pane, so an unwinding assertion drops the pane (and its shell)
        // before the shell's folder, as the passing teardown below does (plan row 188).
        let (kept, hygiene) = mpsc::channel();
        let mut leaf = test_support::ReapedPane(test_support::leaf_saying(""));
        // The pane is a session of the registry, and its child is the one that died at birth
        // (T-05-SESSION-REGISTRY, the note's case 12): the reaper reports that exit, then
        // reserves the last resort, whose variables name its own capability.
        let mut registry = test_support::fixture_registry();
        let dead = test_support::admit_fixture(&mut registry, &mut leaf);
        let crate::PaneChild::Committed(died) = leaf.child else {
            unreachable!("an admitted fixture shows its child")
        };
        registry.child_exited(leaf.identity, died, bt_workbench::session::ExitCause::Own);
        let (token, environment) = reserve_fallback(
            Some("endpoint"),
            &mut registry,
            leaf.identity,
            crate::LeafId {
                tab: crate::TabId(1),
                seat: SeatId(0),
            },
        )
        .expect("a session whose child ended takes its last resort");
        let told = registry
            .attention_of(&token)
            .expect("the reserved last resort has its capability");
        assert_ne!(
            told, dead,
            "the last resort is never the dead child's capability"
        );
        assert!(
            environment.contains(&(
                std::ffi::OsString::from(crate::attention_wire::CAPABILITY_VARIABLE),
                Some(std::ffi::OsString::from(told.to_string())),
            )),
            "{environment:?}"
        );
        assert!(
            registry.by_attention(dead).is_none(),
            "the dead child's capability is refused once its exit is reported"
        );
        leaf.child = crate::PaneChild::Reserved(token);
        leaf.session.launch_for_test().program = Some(PathBuf::from("preferred-shell"));
        // The program that died was a Cygwin bash; the one that lands is Windows PowerShell.
        leaf.session.launch_for_test().program_kind = profiles::ShellProgram::Cygwin;
        let born_grid = leaf.session.conpty_grid();
        let (wake, heard) = waking();
        let worker_wake = Arc::clone(&wake);
        let open = Arc::new(Hold::default());
        open.hold();
        let worker_open = Arc::clone(&open);
        // The retained last-resort command is the claim, so it is the real one that starts — but
        // through the test-shell door (plan row 174): the product's `spawn_last_resort` refuses a
        // fallback a test made, and the door starts it without the account's startup files.
        let shell = pty_door::request(
            move |_| {
                worker_open.pass();
                bt_pty::test_shell::TestShell::spawn_birth_fallback(
                    fallback,
                    born_grid.columns,
                    born_grid.rows,
                    worker_wake,
                    "exited".to_owned(),
                    environment,
                )
                .map(|(session, shell_hygiene)| {
                    let _ = kept.send(shell_hygiene);
                    session
                })
            },
            wake,
        )
        .expect("the fallback birth worker starts");
        let exit = exit_diagnostics::ShellExit::unprobed(
            4,
            Some(23),
            Duration::from_millis(400),
            leaf.session.launch_facts().program.clone(),
            8,
            exit_diagnostics::ShellExitDisposition::BirthDeathFellBack(bt_pty::LAST_RESORT_SHELL),
        );
        let pending = crate::BirthDeathFallback::waiting(&leaf.session, shell, exit);
        leaf.session.shell_falls_back(pending);

        let resized_grid = grid(52, 7);
        let resized_physical = winit::dpi::PhysicalSize::new(777, 333);
        resize_pending_shell(&mut leaf.session, resized_grid, resized_physical);
        assert_eq!(
            leaf.session
                .shell_life()
                .falling_back()
                .and_then(|pending| pending.landing.owed_physical),
            Some(resized_physical),
            "the pending fallback owns the released size"
        );

        open.release();
        wait_for_answer(
            &leaf
                .session
                .shell_life()
                .falling_back()
                .expect("the fallback is pending")
                .landing
                .shell,
            &heard,
        );
        let mut replay = Vec::new();
        assert!(matches!(
            land_birth_death_fallback(&mut leaf, &mut registry, &mut replay)
                .expect("the fallback lands"),
            BirthDeathLanding::FellBack(_)
        ));
        let crate::PaneChild::Committed(landed) = leaf.child else {
            panic!("the landed last resort is the pane's committed child")
        };
        assert!(landed > died);
        assert_eq!(
            registry
                .by_attention(told)
                .map(|found| (found.incarnation, found.phase)),
            Some((landed, bt_workbench::session::ChildPhase::Current)),
            "the last resort answers to its own capability"
        );
        assert!(registry.by_attention(dead).is_none());
        assert!(replay.is_empty());
        assert!(
            leaf.session.shell_life().pty().is_some()
                && leaf.session.shell_life().spawn_fallback.is_none()
        );
        let landed_size = leaf
            .session
            .shell_life()
            .pty()
            .expect("the fallback is seated")
            .size()
            .expect("the fallback PTY reports its size");
        assert_eq!(
            landed_size,
            crate::pty_size(resized_grid, resized_physical),
            "the fallback PTY receives the size released while it was pending"
        );
        assert_eq!(
            leaf.session.launch_facts().profile,
            profiles::fallback_profile_id()
        );
        assert_eq!(
            leaf.session.launch_facts().program.as_deref(),
            Some(Path::new(bt_pty::LAST_RESORT_SHELL))
        );
        // And the spelling it reads is the one the shell that landed prints.
        assert_eq!(
            leaf.session.launch_facts().program_kind,
            profiles::ShellProgram::Native
        );
        let landed_spelling = profiles::printed_path_namespace(
            profiles::index_of_id(profiles::fallback_profile_id()),
            &profiles::ShellProgram::Native,
            &bt_pty::SystemShellEnvironment,
        );
        assert_eq!(
            leaf.session.terminal_model().printed_path_namespace(),
            landed_spelling
        );
        assert_eq!(
            leaf.session.launch_facts().paste_recipient.namespace,
            landed_spelling
        );
        let squeeze = |text: &str| -> String {
            text.chars()
                .filter(|character| !character.is_whitespace())
                .collect()
        };
        let visible = leaf
            .session
            .terminal_model()
            .terminal()
            .visible_text()
            .join("\n");
        // The banner's text, without the dim attribute that wraps it on the wire.
        let shown = banner.replace("\u{1b}[2m", "").replace("\u{1b}[0m", "");
        assert!(squeeze(&visible).contains(&squeeze(&shown)), "{visible:?}");
        // The reaper is what `record_session` inherits its tab count from: a birth death must
        // be decided before the retirement road and leave the pane live, so no restored tab is
        // retired by it. Read through `bt_source`, as the reaper's other wiring pins are.
        let reap = test_support::squeezed_body("Runtime", "reap_exited_tabs");
        let decided = reap
            .find(
                "birth_death_disposition(elapsed,had_output,leaf.shell_life().pty().is_some_and(PtySession::has_birth_fallback),)",
            )
            .expect("the reaper asks the birth-death rule of every exited shell");
        let spared = reap
            .find("any_live=true;continue;}ifindex==active{active_exited_panes.push(*seat);")
            .expect("a birth death leaves the pane live and skips the retirement road");
        assert!(decided < spared, "{reap}");
        assert!(
            reap.contains("ifleaf.shell_life().holds_its_tab(){any_live=true;}"),
            "a pane whose fallback is being born, or which was kept, keeps its tab: {reap}"
        );
        assert!(!tab_has_ended(true, true) && tab_has_ended(true, false));
        drop(leaf);
        drop(crate::lane::receive(
            &hygiene,
            "the fallback shell's hygiene",
        ));
    }

    /// MUTATION (observed RED in T-BIRTH-OFF-WINDOW, again in plan row 167): drop an ordinary
    /// landing's owed size and the PTY remains at its born size. This is the no-regression twin of
    /// the fallback test above. Its shell is a quiet one: the claim needs a live pseudoconsole
    /// and not the default shell, whose history refusal took ~18 s to read back (plan row 167).
    #[test]
    fn a_fresh_birth_still_lands_at_the_size_released_while_it_was_pending() {
        test_support::on_the_window_thread();
        // Declared before the pane, so an unwinding assertion drops the pane (and its shell)
        // before the shell's folder, as the passing teardown below does (plan row 188).
        let (kept, hygiene) = mpsc::channel();
        let mut leaf = test_support::ReapedPane(test_support::leaf_saying(""));
        let born_grid = leaf.session.conpty_grid();
        let decision = crate::BirthDecision {
            started: crate::Started::AsAsked,
            spawn_profile: leaf.session.launch_facts().profile.clone(),
            spawn_place: None,
            at_shell_home: false,
            named: false,
            program: Some(PathBuf::from("fresh-shell")),
            program_kind: crate::profiles::ShellProgram::Native,
            unless_gone: None,
        };
        let seed = crate::LeafSeed {
            profile: leaf.session.launch_facts().profile.clone(),
            ..crate::LeafSeed::default()
        };
        let (wake, heard) = waking();
        let open = Arc::new(Hold::default());
        open.hold();
        let worker_open = Arc::clone(&open);
        let shell = pty_door::request(
            move |_| {
                worker_open.pass();
                test_support::a_quiet_shell(bt_pty::PtySize::cells(
                    born_grid.columns,
                    born_grid.rows,
                ))
                .map(|(session, shell_hygiene)| {
                    let _ = kept.send(shell_hygiene);
                    session
                })
            },
            wake,
        )
        .expect("the fresh birth worker starts");
        leaf.session.await_shell(shell, decision, &seed);

        let resized_grid = grid(57, 9);
        let resized_physical = winit::dpi::PhysicalSize::new(901, 407);
        resize_pending_shell(&mut leaf.session, resized_grid, resized_physical);
        open.release();
        let landing = match leaf
            .session
            .shell_life()
            .birth()
            .map(|birth| &birth.waiting)
        {
            Some(crate::BirthWait::Shell(landing)) => landing,
            _ => panic!("the fresh shell is pending"),
        };
        wait_for_answer(&landing.shell, &heard);
        let mut registry = crate::test_support::reserved_registry(&mut leaf);
        assert!(
            crate::runtime::panes::land_shell_birth(&mut leaf, &mut registry, |_| {})
                .expect("the fresh birth lands")
                .refusal
                .is_none()
        );
        let landed_size = leaf
            .session
            .shell_life()
            .pty()
            .expect("the fresh shell is seated")
            .size()
            .expect("the fresh PTY reports its size");
        assert_eq!(
            landed_size,
            crate::pty_size(resized_grid, resized_physical),
            "the fresh PTY still receives the size released while it was pending"
        );
        drop(leaf);
        drop(crate::lane::receive(&hygiene, "the fresh shell's hygiene"));
    }

    /// MUTATION (observed RED): ignore the byte count and choose the fallback; the disposition
    /// changes, or omit the face feed and the shell's output is the only visible text, or let
    /// `settle_exit_dispositions` relabel a birth death and its line says `retired pane`.
    #[test]
    fn a_birth_death_with_output_keeps_the_pane_and_appends_its_face() {
        let mut pty = bt_pty::PtySession::fake_exited(
            Duration::from_millis(900),
            23,
            "先说出的错误".as_bytes(),
            true,
        );
        assert_eq!(disposition(&mut pty), Some(BirthDeathDisposition::Keep));
        let mut leaf = test_support::leaf_saying("先说出的错误");
        let exit = exit_diagnostics::ShellExit::unprobed(
            4,
            Some(23),
            Duration::from_millis(900),
            Some(PathBuf::from("tools").join("broken-shell")),
            8,
            exit_diagnostics::ShellExitDisposition::BirthDeathPaneKept,
        );
        keep_birth_death_face(&mut leaf.session, &exit, true).expect("the face is appended");
        let visible = leaf
            .session
            .terminal_model()
            .terminal()
            .visible_text()
            .join("\n");
        let compact: String = visible
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect();
        assert!(compact.contains("先说出的错误"), "{visible:?}");
        assert!(
            compact.contains("broken-shellexitedatbirth(code23,900ms)."),
            "{visible:?}"
        );
        assert!(
            matches!(leaf.session.shell_life().phase, crate::Phase::Kept)
                && leaf.session.leaf_wake().is_none()
                && leaf.session.shell_life().pty().is_none()
        );
        assert!(!tab_has_ended(true, true));

        // The reaper settles every collected exit once the turn's retirements are known; a kept
        // birth death beside an ordinary exit in the same active tab, whose pane that turn
        // retires, still says what happened to it.
        let ordinary = exit_diagnostics::ShellExit::unprobed(
            5,
            Some(0),
            Duration::from_secs(60),
            Some(PathBuf::from("sh")),
            8,
            exit_diagnostics::ShellExitDisposition::TabKept,
        );
        let mut exits = vec![(0, exit), (0, ordinary)];
        settle_exit_dispositions(&mut exits, &BTreeSet::new(), 0, true);
        let mut lines = Vec::new();
        exit_diagnostics::say_shell_exits(exits.iter().map(|(_, exit)| exit), |line| {
            lines.push(line.to_owned());
        });
        assert!(lines[0].ends_with("birth death: pane kept)"), "{lines:?}");
        assert!(lines[1].ends_with("retired pane)"), "{lines:?}");
        let reap = test_support::squeezed_body("Runtime", "reap_exited_tabs");
        assert!(
            reap.contains(
                "settle_exit_dispositions(&mutexits,&retired_tabs,active,active_retires_panes);"
            ),
            "the reaper names its exits through the settling rule: {reap}"
        );
    }

    /// RED (row 195, review F6) — **a resumed agent's own end is said as handed back**: the reaper
    /// writes its `shell exited` line with the disposition `handed back`, and the turn's settling
    /// leaves it so even where the same turn retires the active tab's panes.
    ///
    /// MUTATION: drop `HandedBack` from the dispositions `settle_exit_dispositions` leaves as
    /// written, and the line says `retired pane`.
    #[test]
    fn a_resumed_agents_own_end_is_said_as_handed_back() {
        let handed_back = exit_diagnostics::ShellExit::unprobed(
            6,
            Some(1),
            Duration::from_secs(90),
            Some(PathBuf::from("claude.exe")),
            9,
            exit_diagnostics::ShellExitDisposition::HandedBack,
        );
        let mut exits = vec![(0, handed_back)];
        settle_exit_dispositions(&mut exits, &BTreeSet::new(), 0, true);
        let mut lines = Vec::new();
        exit_diagnostics::say_shell_exits(exits.iter().map(|(_, exit)| exit), |line| {
            lines.push(line.to_owned());
        });
        assert_eq!(
            lines,
            ["Folio: pane 6 shell exited code=1 after 90000 ms (claude.exe, tab 9, handed back)"]
        );
        let reap = test_support::squeezed_body("Runtime", "reap_exited_tabs");
        assert!(
            reap.contains("exit_diagnostics::ShellExitDisposition::HandedBack,),"),
            "the reaper says the hand-back, through the probe every exit carries: {reap}"
        );
    }

    /// MUTATION (observed RED): widen `BIRTH_GRACE` to five seconds; this ordinary exit becomes a
    /// birth death and its tab is kept instead of taking the existing retirement road.
    #[test]
    fn an_exit_after_the_birth_grace_retires_as_before() {
        let mut pty =
            bt_pty::PtySession::fake_exited(Duration::from_secs(4), 23, b"ordinary output", true);
        assert_eq!(disposition(&mut pty), None);
        assert!(tab_has_ended(true, false));
        let mut restored_tabs = vec![1, 2, 3];
        restored_tabs.remove(1);
        assert_eq!(
            restored_tabs,
            [1, 3],
            "the ordinary reaper still retires the tab"
        );
    }
}
