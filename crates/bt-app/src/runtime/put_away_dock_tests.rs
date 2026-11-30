//! **On macOS the last window's close puts it away too, and the Dock brings it back** (0.4.10
//! plan row 87, part 87c; T-TRAY-87C-MACOS, the coordinator's rulings R1-R14 of 2026-11-20).
//!
//! The Mac's arms of `put_away_tests`, on that module's fixture run as a Mac
//! ([`PutAwayRun::on_the_platform`]): the close's rules and the first-hide toast asked of
//! `HostPlatform::MacOs`, and the loop with no notification area. They run on every host — the
//! platform is a value (R1) — and natively on a Mac.
//!
//! What only AppKit can answer — that `orderOut:` keeps the window, that a Dock click arrives as a
//! reopen, that the Window menu and the Dock tile list no window it is told to leave out — is the
//! hand check's (the report's §4); what this file holds is what the application does with each.

use super::{CARRY_ASKS, PutAwayRun};
use crate::attention::{self, Reach};
use crate::carry_pass::CarryAsk;
use crate::headless::WindowEffect;
use crate::put_away_activity::QUIET;
use bt_layout::SeatId;
use bt_platform::HostPlatform::MacOs;
use bt_platform::close_road::OwnCloseRoad;
use bt_platform::{AppDelegateEvent, AppDelegateEventKind, AppDelegateOrigin};
use std::time::{Duration, Instant};
use winit::event::WindowEvent;

impl PutAwayRun {
    /// [`PutAwayRun::start_the_run`] on a Mac.
    fn on_a_mac(tag: &str, keeps_running: bool) -> Self {
        Self::start_the_run(tag, keeps_running).on_the_platform(MacOs)
    }

    /// One event the application delegate parked, answered as the loop's turn answers it
    /// (`FolioApp::answer_one_delegate_event`), without the process-wide inbox.
    fn hand_the_delegate(&mut self, origin: AppDelegateOrigin, kind: AppDelegateEventKind) {
        self.application
            .folio
            .answer_one_delegate_event(
                &self.application.event_loop,
                AppDelegateEvent { origin, kind },
            )
            .expect("the delegate's event is answered");
    }

    /// A click on the Dock icon, or `open -a Folio`: AppKit's reopen.
    fn click_the_dock(&mut self) {
        self.hand_the_delegate(
            AppDelegateOrigin::Reopen,
            AppDelegateEventKind::Reopen {
                had_visible_windows: false,
            },
        );
    }

    /// A press on the Dock tile's menu row `row` (`menubar::DOCK`).
    fn press_on_the_dock(&mut self, row: &'static str) {
        self.hand_the_delegate(
            AppDelegateOrigin::Dock,
            AppDelegateEventKind::MenuChosen(bt_platform::menu::MenuChoice::Verb(row)),
        );
    }

    /// The close, then the ledger emptied and the carry asks forgotten: a put-away run, ready for
    /// a road back.
    fn put_away_on_a_mac(tag: &str) -> Self {
        let mut run = Self::on_a_mac(tag, true);
        let _ = run.close();
        assert!(run.window().put_away, "the fixture's window is put away");
        let _ = run.application.event_loop.ledger.take();
        CARRY_ASKS.with_borrow_mut(Vec::clear);
        run
    }
}

/// RED (T1, the Mac's arm; R1, R2 of 2026-11-20) — **with the switch on, a Mac's last window's
/// close puts it away**, by the red button and by the last pane's `Cmd+W` (the final tab's close)
/// alike: hidden and still the registry's, its shells untold, no Recent row, the run's sentinel
/// standing and no exit; and nothing that is Windows' — no icon put up, no first-hide toast.
///
/// PLANT 87c-P13: answer `false` for macOS from `HostPlatform::a_put_away_run_has_a_way_back` —
/// the Mac's last close files its window into Recent with the switch on.
/// PLANT 87c-P62: read the machine in `Runtime::tell_the_first_put_away`
/// (`bt_platform::host_platform()` for its `platform`) — on a Windows runner the Mac's put-away
/// tells the Windows toast.
#[test]
fn with_the_switch_on_a_macs_last_close_puts_it_away() {
    type Road = fn(&mut PutAwayRun) -> Vec<WindowEffect>;
    let roads: [(&str, Road); 2] = [
        ("the red button", PutAwayRun::close),
        ("the last pane's Cmd+W", |run| {
            run.close_by(OwnCloseRoad::FinalTab)
        }),
    ];
    for (index, (road, close)) in roads.into_iter().enumerate() {
        let mut run = PutAwayRun::on_a_mac(&format!("mac-on-{index}"), true);
        let mut effects = close(&mut run);
        run.turn_the_tray().expect("the icon's turn");
        effects.extend(run.application.event_loop.ledger.take());
        assert!(
            effects.contains(&WindowEffect::Visible(false)),
            "{road}: the window leaves the glass: {effects:?}"
        );
        assert!(
            !effects.contains(&WindowEffect::Exit),
            "{road}: the loop is not asked to exit: {effects:?}"
        );
        assert!(
            !effects
                .iter()
                .any(|effect| matches!(effect, WindowEffect::TrayShown(_))),
            "{road}: a Mac puts no icon up: {effects:?}"
        );
        let window = run.window();
        assert!(window.put_away, "{road}: the window is put away");
        assert!(window.leaving.is_none(), "{road}: and not on its way out");
        assert_eq!(
            window.tabs[0].sessions.len(),
            2,
            "{road}: both its shells stay, untold"
        );
        assert!(
            run.app().recent.is_empty(),
            "{road}: no Recent row is filed"
        );
        assert!(
            run.app().notifications.handed_over.is_empty(),
            "{road}: a Mac is told nothing: the Dock icon stays where it is"
        );
        assert!(run.sentinel_stands(), "{road}: the run is still running");
    }
}

/// RED (T2, the Mac's arm; R2's off arm) — **with the switch off, a Mac's last close is the close
/// it always was**: the window is filed into Recent and let go, and the application stays in the
/// Dock — no exit, the run's sentinel standing, nothing put away.
#[test]
fn with_the_switch_off_a_macs_last_close_files_the_window_and_the_application_stays() {
    let mut run = PutAwayRun::on_a_mac("mac-off", false);
    let effects = run.close();
    assert!(
        !effects.contains(&WindowEffect::Exit),
        "the application stays: {effects:?}"
    );
    let window = run.window();
    assert!(!window.put_away, "nothing is put away");
    assert!(window.leaving.is_some(), "the window is on its way out");
    assert_eq!(run.app().recent.len(), 1, "its tab is filed in Recent");
    assert!(run.sentinel_stands(), "and the run goes on, in the Dock");
}

/// RED (T4, the Mac's arm; R4) — **with the switch on, a Mac's last window whose final shell
/// exited is filed and let go, and the application stays**: the close the shells' exit asked for
/// is no put-away, on a Mac as on Windows, and a Mac's run does not end at a close.
#[test]
fn a_macs_last_window_whose_shells_exited_is_filed_and_the_application_stays() {
    let mut run = PutAwayRun::on_a_mac("mac-exited", true);
    let effects = run.close_by(OwnCloseRoad::ShellsExited);
    assert!(
        !effects.contains(&WindowEffect::Exit),
        "the application stays: {effects:?}"
    );
    let window = run.window();
    assert!(!window.put_away, "nothing is put away");
    assert!(window.leaving.is_some(), "the window is on its way out");
    assert_eq!(run.app().recent.len(), 1, "its tab is filed in Recent");
    assert!(run.sentinel_stands(), "and the run goes on, in the Dock");
}

/// RED (87a's review P1-3 on a Mac; the review's P2-4 of 2026-11-20) — **a put-away Mac window
/// whose last shell exits is filed and let go, and the application stays**: the close its final
/// tab asks for when every shell has exited reaches the window while it is away, and it is the
/// Mac's close of a shown window — the window on its way out, its tab filed into Recent, the run's
/// sentinel standing, and no exit once the window has gone. A Dock click then opens a fresh
/// window.
///
/// PLANT 87c-P66: answer `CloseFate::AlreadyAway` for that close in `FolioApp::close_fate` (87a's
/// P23) — the put-away window stays, with nothing in it.
#[test]
fn a_put_away_macs_window_whose_shells_exited_is_filed_and_the_application_stays() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-away-exited");
    let effects = run.close_by(OwnCloseRoad::ShellsExited);
    assert!(
        run.window().leaving.is_some(),
        "the window is on its way out"
    );
    assert_eq!(run.app().recent.len(), 1, "its tab is filed in Recent");
    assert!(run.sentinel_stands(), "the run's sentinel stands");
    let _ = run
        .application
        .folio
        .reap_leaving_windows(&run.application.event_loop, std::time::Instant::now())
        .expect("the reap");
    let reaped = run.application.event_loop.ledger.take();
    assert!(
        !effects.contains(&WindowEffect::Exit) && !reaped.contains(&WindowEffect::Exit),
        "and the application stays in the Dock: {effects:?} {reaped:?}"
    );
    assert!(run.sentinel_stands(), "the run goes on");
}

/// RED (T6, the Mac's arm; R10, R13, R4 of 2026-11-20) — **a click on the Dock icon brings the
/// put-away window back as it was**: on the glass and given the keyboard, with the same tabs as
/// the session writes them (the resume records among them), the same pane ids and the same rows,
/// one round of the carry pass for the agents' hooks, and no window opened.
///
/// PLANT 87c-P50: drop the door from `FolioApp::a_window_for_the_delegate` (the window the reader
/// was last in, answered as before) — the reopen raises the put-away window, which
/// `raise_for_a_launch` refuses, and nothing comes back.
#[test]
fn a_reopen_brings_the_put_away_window_back_as_it_was() {
    let mut run = PutAwayRun::on_a_mac("mac-reopen", true);
    let (tabs, seats, texts) = run.what_the_window_holds();
    let _ = run.close();
    assert!(run.window().put_away, "the fixture's window is put away");
    let _ = run.application.event_loop.ledger.take();
    CARRY_ASKS.with_borrow_mut(Vec::clear);
    run.click_the_dock();
    let effects = run.application.event_loop.ledger.take();
    assert!(
        effects.contains(&WindowEffect::Visible(true)),
        "the window is back on the glass: {effects:?}"
    );
    assert!(
        effects.contains(&WindowEffect::ForegroundTaken),
        "and given the keyboard: {effects:?}"
    );
    assert!(
        !effects.contains(&WindowEffect::WindowOpened),
        "and no second window is opened: {effects:?}"
    );
    assert!(!run.window().put_away, "no longer put away");
    assert_eq!(run.application.folio.windows.len(), 1, "one window");
    assert_eq!(
        run.what_the_window_holds(),
        (tabs, seats, texts),
        "the same tabs as the session writes them, the same panes, the same rows"
    );
    assert_eq!(
        CARRY_ASKS.with_borrow_mut(std::mem::take),
        vec![CarryAsk::HOOKS],
        "one round for the agents' hooks"
    );
}

/// RED (R4 of 2026-11-20, the hand-over; the review's P2-3) — **a file Finder hands over while the
/// run is put away opens in the window brought back**: the door first, then the preview of that
/// file in the window's active tab, and no second window.
///
/// PLANT 87c-P51: take the file's window in `FolioApp::open_one_path_for_the_delegate` as the
/// window the reader was last in (no door) — the preview opens in the hidden window, which stays
/// put away.
/// PLANT 87c-P65: drop `open_preview` from that function's file arm — the window comes back with
/// no preview of the file.
#[test]
fn a_file_handed_over_while_put_away_opens_in_the_window_brought_back() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-file");
    let file = run.dir.join("notes.md");
    std::fs::write(&file, "handed over\n").expect("the file is written");
    run.hand_the_delegate(
        AppDelegateOrigin::OpenUrls,
        AppDelegateEventKind::OpenPaths(vec![file.clone()]),
    );
    let effects = run.application.event_loop.ledger.take();
    assert!(
        effects.contains(&WindowEffect::Visible(true)),
        "the window is back on the glass: {effects:?}"
    );
    assert!(!run.window().put_away, "no longer put away");
    assert!(
        !effects.contains(&WindowEffect::WindowOpened),
        "and the file did not open a second window: {effects:?}"
    );
    let window = run.window();
    let shown: Vec<_> = window.tabs[window.active_tab]
        .preview_panes
        .iter()
        .filter_map(|(_, pane)| match pane.source()? {
            crate::preview::PreviewSource::File(path) => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert!(
        shown
            .iter()
            .any(|path| path.file_name() == file.file_name()),
        "the file is shown in a preview of the window brought back: {shown:?}"
    );
}

/// RED (R3 of 2026-11-20) — **the Dock menu's New tab brings the put-away window back and lands its
/// tab there**: a tab needs a window, and the window the reader was last in is the put-away one.
///
/// PLANT 87c-P53: run the Dock row on the window the reader was last in without the door
/// (`answer_a_menu_row`'s Dock arm) — the tab lands in the hidden window, which stays put away.
#[test]
fn the_docks_new_tab_brings_the_put_away_window_back_and_lands_in_it() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-dock-tab");
    let tabs = run.window().tabs.len();
    run.press_on_the_dock("new-tab");
    let effects = run.application.event_loop.ledger.take();
    assert!(
        effects.contains(&WindowEffect::Visible(true)),
        "the window is back on the glass: {effects:?}"
    );
    assert!(!run.window().put_away, "no longer put away");
    assert_eq!(run.window().tabs.len(), tabs + 1, "and the tab is in it");
}

/// RED (R3 of 2026-11-20; 87b's item 8) — **the Dock menu's New window opens a window of its own
/// and leaves the put-away one away**: one verb, one thing, on the icon's road. The window is
/// asked for there and then (a headless loop opens no second window, so the door's own refusal is
/// the answer, as in the icon's T10), and the put-away window is neither shown nor given the
/// keyboard nor asked to be.
///
/// PLANT 87c-P63: drop the `a_dock_row_opens_a_window_of_its_own` branch from
/// `answer_a_menu_row`'s Dock arm — New window brings the put-away window back as well.
#[test]
fn the_docks_new_window_leaves_the_put_away_window_away() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-dock-window");
    let answered = run.application.folio.answer_one_delegate_event(
        &run.application.event_loop,
        AppDelegateEvent {
            origin: AppDelegateOrigin::Dock,
            kind: AppDelegateEventKind::MenuChosen(bt_platform::menu::MenuChoice::Verb(
                "new-window",
            )),
        },
    );
    assert!(
        answered.is_err(),
        "the headless door opens no second window"
    );
    let effects = run.application.event_loop.ledger.take();
    assert!(
        effects.contains(&WindowEffect::WindowOpened),
        "a window is asked for: {effects:?}"
    );
    assert!(run.window().put_away, "the put-away window stays away");
    assert!(
        !effects.contains(&WindowEffect::Visible(true))
            && !effects.contains(&WindowEffect::ForegroundTaken),
        "and is neither shown nor given the keyboard: {effects:?}"
    );
    assert!(
        !effects.iter().any(|effect| matches!(
            effect,
            WindowEffect::Noted(line) if line.contains("a raise reached the put-away window")
        )),
        "nor raised and refused: {effects:?}"
    );
}

/// RED (R3 of 2026-11-20; the review's P2-1) — **the Dock menu's New window raises the window it
/// opened**: a Dock press does not activate this application, and no window before the new one
/// may be raised to do it (the one the reader was last in may be put away), so the window that
/// opened is raised once it stands — the icon's New window's two lines. The raise follows a window
/// that stands, which no headless loop opens, so the Dock arm's own source is what is read.
///
/// PLANT 87c-P67: drop `raise_the_window_the_icon_named(opened)` from that branch of
/// `answer_a_menu_row` — the new window can open behind the application in front.
#[test]
fn the_docks_new_window_raises_the_window_it_opened() {
    let arm = crate::test_support::squeezed_body("FolioApp", "answer_a_menu_row");
    let branch = arm
        .find("ifself.a_dock_row_opens_a_window_of_its_own(choice){")
        .expect("the Dock's New window has a branch of its own");
    let rest = &arm[branch..];
    let opened = rest
        .find("ifletSome(opened)=self.open_a_window_for_a_launch(")
        .expect("the window is opened on the icon's road");
    let raised = rest
        .find("self.raise_the_window_the_icon_named(opened);")
        .expect("the window opened is raised");
    let spent = rest.find("returnOk(());").expect("the branch is spent");
    assert!(opened < raised && raised < spent, "{rest}");
}

/// RED (R4 of 2026-11-20; the report's §1.0 point 1) — **a put-away window is given the keyboard
/// only by the door**: a launch's raise that reaches it takes no foreground and shows nothing — on
/// macOS taking the foreground orders a window in (`makeKeyAndOrderFront:`) — and says one line.
///
/// PLANT 87c-P52: drop the put-away guard from `FolioApp::raise_for_a_launch` — the raise takes the
/// foreground of the hidden window.
#[test]
fn a_put_away_window_is_never_raised_but_through_the_door() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-raise");
    let id = run.application.id;
    run.application.folio.raise_for_a_launch(id);
    let effects = run.application.event_loop.ledger.take();
    assert!(
        !effects.contains(&WindowEffect::ForegroundTaken)
            && !effects.contains(&WindowEffect::Visible(true)),
        "the hidden window is not given the keyboard: {effects:?}"
    );
    assert!(run.window().put_away, "and stays put away");
    assert!(
        effects.iter().any(|effect| matches!(
            effect,
            WindowEffect::Noted(line) if line.contains("a raise reached the put-away window")
        )),
        "the refused raise is said: {effects:?}"
    );
}

/// RED (R5 of 2026-11-20) — **a put-away window leaves the system's lists of the application's
/// windows, and comes back to them on the way back**: AppKit's Window menu and the Dock tile's
/// list would otherwise offer a row that orders it in behind the door.
///
/// PLANT 87c-P54: drop the `set_listed(true)` from `Runtime::bring_the_window_back_on_the_glass` —
/// the window comes back and stays off the lists.
#[test]
fn a_put_away_window_leaves_the_window_list_and_comes_back_to_it() {
    let mut run = PutAwayRun::on_a_mac("mac-list", true);
    let effects = run.close();
    assert!(
        effects.contains(&WindowEffect::WindowListed(false)),
        "off the lists while away: {effects:?}"
    );
    run.click_the_dock();
    let effects = run.application.event_loop.ledger.take();
    assert!(
        effects.contains(&WindowEffect::WindowListed(true)),
        "and back on them with the window: {effects:?}"
    );
}

/// RED (brief test 5, R14 of 2026-11-20; GitHub issue #5's road for a put-away window) — **news
/// that a put-away window is visible again composes nothing**: AppKit raises `Occluded(false)` when
/// a window is ordered in, and its arm publishes an expose frame; for a window that is put away the
/// publish gate answers it with no frame and nothing filed in the slot, so no picture is drawn
/// for a window nobody can see and no turn is asked to draw one.
///
/// PLANT: 87a's P15 (drop the `put_away` gate at the top of `Runtime::publish_frame_inner`) — the
/// news composes a frame for the put-away window.
#[test]
fn a_put_away_windows_visible_news_composes_nothing() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-occluded");
    let composed = run.window().composed_terminal_frames;
    let overwrites = run.window().pending_frames.overwrites();
    run.application.window_event(WindowEvent::Occluded(false));
    assert_eq!(
        run.window().composed_terminal_frames,
        composed,
        "no frame is composed for a window off the glass"
    );
    assert_eq!(
        run.window().pending_frames.overwrites(),
        overwrites,
        "and nothing is filed in the slot"
    );
    assert!(run.window().put_away, "the news brings nothing back");
}

/// RED (T20, the Mac's arm; R8 of T-TRAY-87D) — **turning the switch off on a Mac brings the
/// put-away window back on the loop's next turn**, once, with no notification area to take an
/// icon down from: Off is the old close exactly, and no window is left hidden.
///
/// PLANT 87c-P61: move the bring-back of `FolioApp::settle_tray`'s Off arm under the
/// notification-area term — on a Mac the window stays put away with the switch off.
#[test]
fn turning_the_switch_off_on_a_mac_brings_the_put_away_window_back() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-off-turn");
    run.switch(false);
    run.application
        .folio
        .about_to_wait_inner(&run.application.event_loop);
    let effects = run.application.event_loop.ledger.take();
    assert_eq!(
        effects
            .iter()
            .filter(|effect| **effect == WindowEffect::Visible(true))
            .count(),
        1,
        "the window is back on the glass, once: {effects:?}"
    );
    assert!(!run.window().put_away, "and no longer put away");
    assert!(run.sentinel_stands(), "the run goes on");
}

/// The step of the quit under way.
fn the_quits_step(run: &mut PutAwayRun) -> crate::quit::QuitStep {
    run.app()
        .quit
        .as_ref()
        .map(crate::quit::Quit::step)
        .expect("a quit is under way")
}

/// RED (T10m; 87e's R7 on a Mac; the coordinator's item 9 of 2026-11-20) — **a person's quit of a
/// put-away Mac run asks on the window brought back**: `Cmd+Q` from the menu bar of another
/// window's focus, the Dock tile's Quit, AppKit's quit with no system reason — while a command
/// runs, the one door back is taken first, and the card stands on the window on the glass.
///
/// PLANT: 87e-P37 (drop the bring-back from `FolioApp::begin_quit_if_asked`) — the card stands on
/// a window nobody can see.
#[test]
fn a_persons_quit_of_a_put_away_mac_run_asks_on_the_window_brought_back() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-quit-asks");
    run.a_command_runs();
    run.application
        .folio
        .begin_the_systems_quit_for(bt_platform::QuitReason::NoneGiven);
    run.application
        .folio
        .begin_quit_if_asked()
        .expect("the quit begins");
    assert_eq!(
        the_quits_step(&mut run),
        crate::quit::QuitStep::Ask,
        "a person's quit asks while a command runs"
    );
    let effects = run.application.event_loop.ledger.take();
    assert!(
        effects.contains(&WindowEffect::Visible(true)),
        "the window is shown: {effects:?}"
    );
    assert!(!run.window().put_away, "it is back on the glass");
    assert!(
        run.application.runtime().quit_card_layout().is_some(),
        "and the card stands on it"
    );
}

/// RED (T14m; 87e's R9 on a Mac; the review's P2-2) — **a log-out reaches a put-away Mac run and
/// leaves without asking**, a command running or not: nobody is there to answer, so no card is
/// put up and the window is not shown for one; the quit goes on to its documents, and its way out
/// writes the layout, the put-away window in it, claims the clean exit and asks the loop to exit.
///
/// PLANT: 87e-P42 (drop the begin-and-answer block from `FolioApp::begin_the_systems_quit_for`) —
/// the log-out stands asking.
/// PLANT 87c-P64: answer the quit's write in `FolioApp::settle_quit`'s `Write` arm without the
/// flush (`session_store.flush_for_quit` dropped) — the way out leaves no layout.
#[test]
fn a_macs_log_out_writes_a_put_away_runs_layout_and_leaves() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-log-out");
    run.a_command_runs();
    // The layout on the disk is the quit's own write, not the one the close left.
    let _ = std::fs::remove_file(run.dir.join("session.json"));
    run.application
        .folio
        .begin_the_systems_quit_for(bt_platform::QuitReason::LogOut);
    assert_eq!(
        the_quits_step(&mut run),
        crate::quit::QuitStep::Documents,
        "the log-out asks nothing"
    );
    assert!(
        run.application.runtime().quit_card_layout().is_none(),
        "no card is put up"
    );
    assert!(
        !run.application
            .event_loop
            .ledger
            .take()
            .contains(&WindowEffect::Visible(true)),
        "and the window is not shown for one"
    );
    assert!(run.window().put_away, "it is still put away");
    let effects = run.turn_the_quit_to_its_end();
    assert!(
        effects.contains(&WindowEffect::Exit),
        "the run leaves: {effects:?}"
    );
    assert!(
        !effects.contains(&WindowEffect::Visible(true)),
        "and its way out shows nothing: {effects:?}"
    );
    assert_eq!(
        run.written_windows(),
        1,
        "the layout is written, the put-away window in it"
    );
    assert!(!run.sentinel_stands(), "the run claims its clean exit");
}

/// The loop's activity fold, as its turn runs it after every window's turn
/// (`FolioApp::settle_the_put_away_activity`), its effects taken. The fold alone and not the whole
/// turn: the fixture's shell stands for a process no fixture starts, and a turn's reaper would read
/// its exit (`test_support::land_a_live_shell`); where the turn runs the fold is pinned by
/// [`the_turn_settles_the_activity_after_every_windows_turn`].
fn a_turn(run: &mut PutAwayRun) -> Vec<WindowEffect> {
    a_turn_at(run, Instant::now()).0
}

/// [`a_turn`] on the turn's clock `now`, with the wake the fold asks of the loop (the end of the
/// quiet stretch while the activity is held; 0.4.11 plan row 15, part (b)).
fn a_turn_at(run: &mut PutAwayRun, now: Instant) -> (Vec<WindowEffect>, Option<Instant>) {
    let wake = run
        .application
        .folio
        .settle_the_put_away_activity(&run.application.event_loop, now);
    (run.application.event_loop.ledger.take(), wake)
}

/// How many times `effect` is among `effects`.
fn times_seen(effects: &[WindowEffect], effect: &WindowEffect) -> usize {
    effects.iter().filter(|seen| *seen == effect).count()
}

/// RED (TA1; R14 of 2026-11-12, R6, R7 of 2026-11-20) — **a put-away run that works holds the
/// activity, once, and lets it go when the window comes back**: begun on the first turn after the
/// close with a command running, not begun again on the next turn, ended on the turn after the
/// Dock brings the window back.
#[test]
fn a_put_away_run_that_works_holds_the_activity_until_the_window_is_back() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-activity");
    run.a_command_runs();
    let first = a_turn(&mut run);
    assert_eq!(
        times_seen(&first, &WindowEffect::ActivityHeld),
        1,
        "the first turn begins it: {first:?}"
    );
    let second = a_turn(&mut run);
    assert_eq!(
        times_seen(&second, &WindowEffect::ActivityHeld),
        0,
        "the next turn holds the one begun: {second:?}"
    );
    assert_eq!(
        times_seen(&second, &WindowEffect::ActivityLetGo),
        0,
        "{second:?}"
    );
    run.click_the_dock();
    assert!(!run.window().put_away, "the Dock brought the window back");
    let back = a_turn(&mut run);
    assert_eq!(
        times_seen(&back, &WindowEffect::ActivityLetGo),
        1,
        "the turn after the window is back lets it go: {back:?}"
    );
    assert_eq!(
        times_seen(&back, &WindowEffect::ActivityHeld),
        0,
        "{back:?}"
    );
}

/// RED (TA2; R7, item 19 of 2026-11-14) — **a put-away run with nothing running holds none, and a
/// shown run that works holds none**: the activity is the put-away run's, and only while work runs
/// (`crate::running_work`, the quit's reader).
///
/// PLANT 87c-P58: answer `a_window_is_put_away` alone from
/// `put_away_activity::the_activity_is_wanted` — the idle put-away run holds one.
/// The shown half stands on the fold's own reading as well: it reads no work while nothing is put
/// away, so 87c-P55 (the term dropped from `the_activity_is_wanted` alone) is red in that
/// function's own test and leaves this one green.
#[test]
fn an_idle_put_away_run_and_a_shown_run_hold_no_activity() {
    let mut idle = PutAwayRun::put_away_on_a_mac("mac-activity-idle");
    let turn = a_turn(&mut idle);
    assert_eq!(
        times_seen(&turn, &WindowEffect::ActivityHeld),
        0,
        "nothing runs, nothing is held: {turn:?}"
    );

    let mut shown = PutAwayRun::on_a_mac("mac-activity-shown", true);
    shown.a_command_runs();
    let _ = shown.application.event_loop.ledger.take();
    let turn = a_turn(&mut shown);
    assert_eq!(
        times_seen(&turn, &WindowEffect::ActivityHeld),
        0,
        "a window on the glass is App Nap's to judge: {turn:?}"
    );
}

/// RED (TA3) — **the work's end lets the activity go while the window stays away**, and the run's
/// end lets it go for good: after `App::finish` no turn begins it again.
///
/// PLANT 87c-P57: drop `put_away_activity.let_go_for_good()` from `App::finish` — the activity is
/// held past the run's end.
#[test]
fn the_works_end_and_the_runs_end_let_the_activity_go() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-activity-ends");
    run.a_command_runs();
    let _ = a_turn(&mut run);
    run.the_command_ends();
    let ended = a_turn(&mut run);
    assert_eq!(
        times_seen(&ended, &WindowEffect::ActivityLetGo),
        1,
        "the command's end lets it go: {ended:?}"
    );
    assert!(run.window().put_away, "and the window stays away");

    run.a_command_runs();
    let again = a_turn(&mut run);
    assert_eq!(
        times_seen(&again, &WindowEffect::ActivityHeld),
        1,
        "{again:?}"
    );
    run.app().finish();
    let finished = run.application.event_loop.ledger.take();
    assert_eq!(
        times_seen(&finished, &WindowEffect::ActivityLetGo),
        1,
        "the run's end lets it go: {finished:?}"
    );
    let after = a_turn(&mut run);
    assert_eq!(
        times_seen(&after, &WindowEffect::ActivityHeld),
        0,
        "and no turn after the end begins it: {after:?}"
    );
}

/// RED (TA4) — **the turn runs the activity fold after every window's turn, beside the run's
/// icon**: what the windows' attention passes settled on this turn (an agent's turn heard) is read
/// on this turn, and the fold is never skipped by a turn that reaches the icon.
///
/// PLANT 87c-P56: drop the `settle_the_put_away_activity` call from `FolioApp::about_to_wait_inner`
/// — no turn begins the activity.
#[test]
fn the_turn_settles_the_activity_after_every_windows_turn() {
    let turn = crate::test_support::squeezed_body("FolioApp", "about_to_wait_inner");
    let windows = turn
        .find("forindexin0..self.windows.len()")
        .expect("the windows take their turns");
    let icon = turn
        .find("self.tell_the_tray();")
        .expect("the run's icon is told");
    let activity = turn
        .find("self.settle_the_put_away_activity(event_loop,Instant::now());")
        .expect("the activity is settled");
    assert!(windows < icon && icon < activity, "{turn}");
}

/// RED (0.4.11 plan row 15, part (b)) — **work that has written nothing for the quiet stretch
/// lets the activity go while the window stays away, and the next output begins it again**.
/// Measured with 0.4.10 on the Mac mini: a put-away window holding one idle `sleep 900` kept
/// Activity Monitor's App Nap column at No for as long as the command ran. While the activity is
/// held, the fold asks the loop for a wake at the end of the stretch, so that the turn that lets
/// it go comes even when nothing else wakes a put-away run.
///
/// PLANT k15-P2: drop the last-output term from `put_away_activity::the_activity_is_wanted` -
/// the quiet command holds the activity past the stretch.
#[test]
fn quiet_work_lets_the_activity_go_and_its_next_output_begins_it_again() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-activity-quiet");
    run.a_command_runs();
    let spoke = run
        .app()
        .put_away_activity
        .last_output()
        .expect("the command's bytes were heard");
    let (first, wake) = a_turn_at(&mut run, spoke);
    assert_eq!(
        times_seen(&first, &WindowEffect::ActivityHeld),
        1,
        "{first:?}"
    );
    assert_eq!(
        wake,
        Some(spoke + QUIET),
        "the loop is woken for the stretch's end"
    );
    let (inside, _) = a_turn_at(&mut run, spoke + QUIET - Duration::from_millis(1));
    assert_eq!(
        times_seen(&inside, &WindowEffect::ActivityLetGo),
        0,
        "{inside:?}"
    );
    let (quiet, wake) = a_turn_at(&mut run, spoke + QUIET);
    assert_eq!(
        times_seen(&quiet, &WindowEffect::ActivityLetGo),
        1,
        "the quiet stretch lets it go: {quiet:?}"
    );
    assert_eq!(wake, None, "and nothing more is asked of the loop");
    assert!(run.window().put_away, "the window stays away");
    assert!(
        run.application
            .folio
            .every_windows_running_work()
            .expect("the windows are read")
            .any(),
        "with the command still running"
    );
    let resumed = spoke + Duration::from_secs(60);
    run.app().put_away_activity.heard_output(resumed);
    let (again, wake) = a_turn_at(&mut run, resumed);
    assert_eq!(
        times_seen(&again, &WindowEffect::ActivityHeld),
        1,
        "output begins it again: {again:?}"
    );
    assert_eq!(wake, Some(resumed + QUIET));
}

/// RED (0.4.11 plan row 15, part (b)) — **the drain tells the activity a pane wrote, and the
/// loop's wake carries the stretch's end**: the stamp beside the web engine's stir, on any drain
/// that took bytes; the fold's answer joined to the loop's last wake.
#[test]
fn the_drain_stamps_the_output_and_the_loop_wakes_for_the_quiet_stretch() {
    let drain = crate::test_support::squeezed_body("Runtime", "drain_pty");
    assert!(
        drain.contains(
            "ifoutcomes.iter().any(|outcome|outcome.bytes>0){self.app.web_warmup.stir(now);self.app.put_away_activity.heard_output(now);}"
        ),
        "{drain}"
    );
    let turn = crate::test_support::squeezed_body("FolioApp", "about_to_wait_inner");
    assert!(
        turn.contains(
            "wake_owner::owned(WakeOwner::PutAwayQuiet,quiet_wake),]);self.park_until(event_loop,wake);"
        ),
        "{turn}"
    );
}

/// **A turn's end in this run's put-away window, raised through attention's door**
/// (`Runtime::raise_attention`) on the pane `seat` of its first tab, its reach decided on the
/// window's own place as a pass decides it (`notify::desktop_reach`, the tab not the one looked at:
/// the window is put away), the place sampled first as the turn's head samples it. Answers the
/// reach, the ledger's effects taken.
fn a_turn_ends_while_away(run: &mut PutAwayRun, seat: SeatId) -> (Reach, Vec<WindowEffect>) {
    let id = run.application.id;
    let mut runtime = run
        .application
        .folio
        .runtime(id)
        .expect("the put-away window is the registry's");
    runtime.observe_window_place();
    let reach = crate::notify::desktop_reach(false, runtime.window.place());
    let tab = runtime.window.tabs[0].id;
    runtime
        .raise_attention(vec![crate::AttentionDelivery {
            tab,
            seat,
            reach,
            why: attention::Why::TurnEnd,
            title: "claude".to_owned(),
            body: None,
        }])
        .expect("the delivery is raised");
    (reach, run.application.event_loop.ledger.take())
}

/// Folio is the active application, or another application is in front: what
/// `bt_platform::application_is_active` answers the window's next sample.
fn folio_is_active(run: &mut PutAwayRun, active: bool) {
    let answers = &run.window().window.answers;
    answers.set(crate::headless::PlatformAnswers {
        application_is_active: active,
        ..answers.get()
    });
}

/// The fixture tab's pane that does not hold its focus: the agent's, in the tests below.
fn the_other_pane(run: &mut PutAwayRun) -> SeatId {
    let tab = &run.window().tabs[0];
    tab.seats
        .terminals()
        .into_iter()
        .find(|seat| *seat != tab.focused_leaf)
        .expect("the fixture's tab holds two panes")
}

/// RED (0.4.11 plan row 15, part (c)) — **a turn that ends in a window put away on a Mac bounces
/// the Dock, and the Dock's click brings the window back on the agent's pane**: the Agents page's
/// Mac row (*"Bounces the Dock icon when an agent finishes a turn in a window out of sight.
/// Minimised windows get a desktop message."*), which the 87c hand check's step 11 (i) now checks.
/// With another application in front — the person clicked away after the put-away — the bounce is
/// the flash (`bt_platform::flash_window`, `requestUserAttention:`), no message reaches the
/// desktop, and the click spends the bounce's record.
///
/// PLANT k15-P4: drop the `open_the_flashed_pane` call from `FolioApp::bring_the_window_back` -
/// the window comes back on the pane it was put away on.
#[test]
fn a_turn_end_while_put_away_on_a_mac_bounces_the_dock_and_the_click_lands_on_its_pane() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-bounce");
    folio_is_active(&mut run, false);
    let agent = the_other_pane(&mut run);
    let (reach, effects) = a_turn_ends_while_away(&mut run, agent);
    assert_eq!(
        reach,
        Reach::Flash,
        "out of sight, with the Dock to call to"
    );
    assert_eq!(
        times_seen(&effects, &WindowEffect::Flashed),
        1,
        "the Dock bounces: {effects:?}"
    );
    assert!(
        run.app().notifications.handed_over.is_empty(),
        "and nothing reaches the desktop"
    );
    assert!(
        run.window().taskbar_flash.is_some(),
        "the bounce is recorded"
    );

    run.click_the_dock();
    assert!(!run.window().put_away, "the Dock brought the window back");
    assert_eq!(
        run.window().tabs[0].focused_leaf,
        agent,
        "on the agent's pane"
    );
    assert!(
        run.window().taskbar_flash.is_none(),
        "the bounce is answered"
    );
}

/// RED (0.4.11 plan row 15, part (c), the review's M1) — **a turn that ends while Folio is still
/// the active application goes to the desktop, not to the Dock**: a put-away by the red button,
/// `Cmd+W` or Close Window leaves Folio active, its menu bar up, until the person clicks into
/// another application, and `requestUserAttention:` does nothing while it is. So the turn's end is
/// the desktop message — shown as a banner while Folio is in front (`willPresentNotification`), as
/// 0.4.10 showed it — and no bounce: the 87c hand check's step 11 (ii).
///
/// PLANT k15-P6: drop `!place.application_is_active` from `notify::desktop_reach`'s icon arm - the
/// turn's end bounces a Dock that does nothing while Folio is active, and reaches nobody.
#[test]
fn a_turn_end_while_put_away_and_folio_still_active_is_a_desktop_message() {
    let mut run = PutAwayRun::put_away_on_a_mac("mac-still-active");
    folio_is_active(&mut run, true);
    let agent = the_other_pane(&mut run);
    let (reach, effects) = a_turn_ends_while_away(&mut run, agent);
    assert_eq!(
        reach,
        Reach::Toast,
        "the Dock's bounce is a no-op while Folio is active"
    );
    assert_eq!(
        times_seen(&effects, &WindowEffect::Flashed),
        0,
        "no bounce asked: {effects:?}"
    );
    assert_eq!(
        run.app().notifications.handed_over.len(),
        1,
        "the message reaches the desktop"
    );
    assert!(
        run.window().taskbar_flash.is_none(),
        "no bounce is recorded"
    );
}

/// RED (0.4.11 plan row 15, part (c)) — **and on Windows the put-away window's turn end is still
/// a desktop message**: its taskbar button went with the hidden window, so there is no icon to
/// flash (`notify::the_icon_stands_for_a_put_away_window`), and the Agents page's Windows row is
/// unchanged; a window put away with no turn ending comes back where it was.
#[test]
fn a_turn_end_while_put_away_on_windows_is_a_desktop_message() {
    let mut run = PutAwayRun::start_the_run("windows-message", true);
    let _ = run.close();
    assert!(run.window().put_away, "put away on Windows");
    let _ = run.application.event_loop.ledger.take();
    // The first put-away's own notification (part 87d) is not this test's.
    run.app().notifications.handed_over.clear();
    let agent = the_other_pane(&mut run);
    let (reach, effects) = a_turn_ends_while_away(&mut run, agent);
    assert_eq!(reach, Reach::Toast);
    assert_eq!(
        times_seen(&effects, &WindowEffect::Flashed),
        0,
        "{effects:?}"
    );
    assert_eq!(
        run.app().notifications.handed_over.len(),
        1,
        "the message reaches the desktop"
    );

    let mut quiet = PutAwayRun::put_away_on_a_mac("mac-no-bounce");
    let focused = quiet.window().tabs[0].focused_leaf;
    quiet.click_the_dock();
    assert_eq!(
        quiet.window().tabs[0].focused_leaf,
        focused,
        "no bounce, no pane changed"
    );
}

/// The frame's full screen, as the test scripts it: the test plays AppKit's notifications (and
/// the vendored winit delegate's failure notices) itself, as a Mac's watch would hear them.
fn set_full_screen(run: &mut PutAwayRun, state: bt_platform::FullScreen) {
    run.window().custom_window_frame.full_screen.set(state);
}

/// Whether a line containing `text` was said in `diagnostics.log`.
fn noted(effects: &[WindowEffect], text: &str) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, WindowEffect::Noted(line) if line.contains(text)))
}

/// The close waits re-run on the loop's turn (`FolioApp::settle_close_waits`), its effects taken.
fn the_waits_turn(run: &mut PutAwayRun) -> Vec<WindowEffect> {
    run.application
        .folio
        .settle_close_waits(&run.application.event_loop, std::time::Instant::now())
        .expect("the waits' turn");
    run.application.event_loop.ledger.take()
}

/// RED (0.4.11 plan row 15, part (a); R10 of 2026-11-12, answered by the 87c hand check 10) — **a
/// full-screen window's put-away leaves full screen first, and puts the window away once it is
/// out**: the close asks the frame to leave full screen and hides nothing; while AppKit's exit
/// runs, a turn puts nothing away and a second close asks no second exit; on the first turn after
/// the exit has ended — the test sets the frame `Off` itself, as AppKit's `DidExit` would — the
/// held close is re-run and the window put away, its line naming the road of the close it held
/// (the newest, row 103's rule: the re-run keeps the arrival) — and the turn after does nothing
/// again.
///
/// PLANT k15-P1: answer `false` at once from `Runtime::leave_full_screen_before_the_put_away` — the
/// full-screen window is ordered out of its Space, which stays behind empty.
/// PLANT k15-P5: drop `runtime.mark_close_rerun(true)` from `FolioApp::settle_close_waits`'s
/// full-screen re-run - the re-run is read as a new request, and the line names the re-run's own
/// road instead of the held close's `final-tab`.
#[test]
fn a_full_screen_window_leaves_full_screen_before_it_is_put_away() {
    use bt_platform::FullScreen;
    let mut run = PutAwayRun::on_a_mac("mac-full-screen", true);
    set_full_screen(&mut run, FullScreen::On);
    let asked = run.close_by(OwnCloseRoad::CaptionButton);
    assert_eq!(
        times_seen(&asked, &WindowEffect::FullScreenLeft),
        1,
        "the close asks the window to leave full screen: {asked:?}"
    );
    assert!(
        !asked.contains(&WindowEffect::Visible(false)),
        "and does not order it out of its Space: {asked:?}"
    );
    assert!(!run.window().put_away, "nothing is put away yet");
    assert_eq!(
        run.window().custom_window_frame.full_screen.get(),
        FullScreen::Leaving,
        "the window is on its way out of full screen"
    );

    let leaving = the_waits_turn(&mut run);
    assert!(
        !leaving.contains(&WindowEffect::Visible(false)),
        "a turn while the exit runs puts nothing away: {leaving:?}"
    );
    let again = run.close_by(OwnCloseRoad::FinalTab);
    assert_eq!(
        times_seen(&again, &WindowEffect::FullScreenLeft),
        0,
        "a second close waits with the first: no second exit: {again:?}"
    );
    assert!(!run.window().put_away, "still nothing put away");

    set_full_screen(&mut run, FullScreen::Off);
    let out = the_waits_turn(&mut run);
    assert!(
        out.contains(&WindowEffect::Visible(false)),
        "out of full screen, the window is put away: {out:?}"
    );
    let window = run.window();
    assert!(window.put_away, "put away");
    assert!(window.leaving.is_none(), "and not on its way out");
    let lines = super::close_lines_of(&out);
    assert_eq!(lines.len(), 1, "one close line: {lines:?}");
    assert!(
        lines[0].starts_with("Folio: last window put away — ")
            && lines[0].contains("road=final-tab"),
        "the re-run keeps the arrival of the close it holds, the newest one: {lines:?}"
    );
    assert!(run.sentinel_stands(), "the run is still running");
    let after = the_waits_turn(&mut run);
    assert!(
        !after.iter().any(|effect| matches!(
            effect,
            WindowEffect::Visible(_) | WindowEffect::FullScreenLeft
        )),
        "the wait is spent: {after:?}"
    );
}

/// RED (0.4.11 plan row 15, part (a), the review's S1) — **an exit AppKit does not start puts the
/// window away as it stands**: the frame's leave answers `Err` when no `WillExit` came inside the
/// toggle (a toggle AppKit drops says nothing at all, measured), so the close takes the ordinary
/// road on the close itself and says why — no wait is left behind for a later turn to spend.
///
/// PLANT k15-P7: hold the close in `Runtime::leave_full_screen_before_the_put_away`'s refused arm
/// instead of answering `false` - the window waits for an exit that never starts, and every later
/// close does nothing.
#[test]
fn an_exit_appkit_does_not_start_puts_the_window_away_as_it_stands() {
    use bt_platform::FullScreen;
    let mut run = PutAwayRun::on_a_mac("mac-exit-dropped", true);
    set_full_screen(&mut run, FullScreen::On);
    run.window().custom_window_frame.drops_the_exit.set(true);
    let effects = run.close_by(OwnCloseRoad::CaptionButton);
    assert_eq!(
        times_seen(&effects, &WindowEffect::FullScreenLeft),
        1,
        "the exit is asked: {effects:?}"
    );
    assert!(
        effects.contains(&WindowEffect::Visible(false)),
        "and, not started, the window is put away on the close itself: {effects:?}"
    );
    assert!(
        noted(&effects, "the window is put away as it stands"),
        "and the refusal is said: {effects:?}"
    );
    assert!(run.window().put_away, "put away");
    let after = the_waits_turn(&mut run);
    assert!(
        !after.iter().any(|effect| matches!(
            effect,
            WindowEffect::Visible(_) | WindowEffect::FullScreenLeft
        )),
        "nothing is left waiting: {after:?}"
    );
}

/// RED (0.4.11 plan row 15, part (a), the review's S1) — **an exit that ends in full screen drops
/// the close it held**: AppKit failed it (`windowDidFailToExitFullScreen:`, which the vendored
/// winit's delegate passes on, and the frame reads `On` again), or the window went back into full
/// screen (`Entering`). Either way the turn drops the held close, says so and puts nothing away;
/// when the person later leaves full screen by hand nothing is put away then either; and the next
/// close is asked afresh.
///
/// PLANT k15-P8: keep waiting in `Runtime::the_full_screen_put_away_goes_on` when an exit ends in
/// full screen - the stale close puts the window away when the person next leaves full screen.
#[test]
fn an_exit_that_ends_in_full_screen_drops_the_close_it_held() {
    use bt_platform::FullScreen;
    for (tag, ended_in) in [
        ("mac-exit-failed", FullScreen::On),
        ("mac-entered-again", FullScreen::Entering),
    ] {
        let mut run = PutAwayRun::on_a_mac(tag, true);
        set_full_screen(&mut run, FullScreen::On);
        let _ = run.close_by(OwnCloseRoad::CaptionButton);
        assert_eq!(
            run.window().custom_window_frame.full_screen.get(),
            FullScreen::Leaving,
            "{tag}: the exit is under way"
        );
        set_full_screen(&mut run, ended_in);
        let dropped = the_waits_turn(&mut run);
        assert!(
            !dropped.contains(&WindowEffect::Visible(false)),
            "{tag}: nothing is put away: {dropped:?}"
        );
        assert!(
            noted(&dropped, "the close it held is dropped"),
            "{tag}: the drop is said: {dropped:?}"
        );
        if ended_in == FullScreen::Entering {
            set_full_screen(&mut run, FullScreen::On);
            let _ = the_waits_turn(&mut run);
        }

        // Later, the person leaves full screen by hand: the old close is not re-run.
        set_full_screen(&mut run, FullScreen::Leaving);
        let _ = the_waits_turn(&mut run);
        set_full_screen(&mut run, FullScreen::Off);
        let later = the_waits_turn(&mut run);
        assert!(
            !later.contains(&WindowEffect::Visible(false)),
            "{tag}: no stale put-away: {later:?}"
        );
        assert!(!run.window().put_away, "{tag}: the window stays");

        let again = run.close_by(OwnCloseRoad::CaptionButton);
        assert!(
            again.contains(&WindowEffect::Visible(false)),
            "{tag}: the next close, on the desktop, puts the window away at once: {again:?}"
        );
    }
}

/// RED (0.4.11 plan row 15, part (a), the review's S1) — **a close during the entry into full
/// screen waits for it, then leaves full screen, then puts the window away**: ordered out mid-entry
/// the window would leave its new Space behind, as one ordered out of full screen does. And an
/// entry that fails puts the window away from the desktop, on the turn it is heard.
///
/// PLANT k15-P9: answer `false` from `Runtime::leave_full_screen_before_the_put_away` for a window
/// on its way in - it is ordered out mid-entry.
#[test]
fn a_close_while_entering_full_screen_waits_for_the_entry() {
    use bt_platform::FullScreen;
    let mut run = PutAwayRun::on_a_mac("mac-entering", true);
    set_full_screen(&mut run, FullScreen::Entering);
    let asked = run.close_by(OwnCloseRoad::CaptionButton);
    assert_eq!(
        times_seen(&asked, &WindowEffect::FullScreenLeft),
        0,
        "no exit is asked mid-entry: {asked:?}"
    );
    assert!(
        !asked.contains(&WindowEffect::Visible(false)),
        "and nothing is ordered out mid-entry: {asked:?}"
    );
    let entering = the_waits_turn(&mut run);
    assert!(
        !entering.contains(&WindowEffect::Visible(false)),
        "a turn while the entry runs puts nothing away: {entering:?}"
    );

    set_full_screen(&mut run, FullScreen::On);
    let entered = the_waits_turn(&mut run);
    assert_eq!(
        times_seen(&entered, &WindowEffect::FullScreenLeft),
        1,
        "once in, the re-run asks the exit: {entered:?}"
    );
    assert!(
        !entered.contains(&WindowEffect::Visible(false)),
        "and waits for it: {entered:?}"
    );
    set_full_screen(&mut run, FullScreen::Off);
    let out = the_waits_turn(&mut run);
    assert!(
        out.contains(&WindowEffect::Visible(false)),
        "out of full screen, the window is put away: {out:?}"
    );
    assert!(run.window().put_away, "put away");

    let mut failed = PutAwayRun::on_a_mac("mac-entry-failed", true);
    set_full_screen(&mut failed, FullScreen::Entering);
    let _ = failed.close_by(OwnCloseRoad::CaptionButton);
    set_full_screen(&mut failed, FullScreen::Off);
    let back = the_waits_turn(&mut failed);
    assert_eq!(
        times_seen(&back, &WindowEffect::FullScreenLeft),
        0,
        "{back:?}"
    );
    assert!(
        back.contains(&WindowEffect::Visible(false)),
        "the entry failed: the window is put away from the desktop: {back:?}"
    );
}

/// RED (0.4.11 plan row 15, part (a)) — **a window not in full screen is put away at once**, as
/// before the row: no exit is asked and no turn is waited for.
#[test]
fn a_window_on_the_desktop_is_put_away_at_once() {
    let mut run = PutAwayRun::on_a_mac("mac-desktop", true);
    let effects = run.close();
    assert_eq!(
        times_seen(&effects, &WindowEffect::FullScreenLeft),
        0,
        "{effects:?}"
    );
    assert!(
        effects.contains(&WindowEffect::Visible(false)),
        "{effects:?}"
    );
    assert!(run.window().put_away, "put away on the close itself");
}
