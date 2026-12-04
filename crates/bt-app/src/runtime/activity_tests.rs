//! **The per-tab activity model, written by the window's own doors** (T-05-RECENT-MODEL): a
//! path verdict landing for a pane, the person's open onto a preview surface, and the model
//! across a tab's move and its close.

use crate::computation_lane::ComputationId;
use crate::headless::{HeadlessApplication, HeadlessFolio};
use crate::tab_activity::{ActivityWitness, Sighting, TabActivity};
use crate::test_support::{cross_tab, seat_of, tab_with_a_preview};
use crate::{DecorationWorkerCompletion, LeafId, MathWorkerResult, ShellAddress, TabId, TabState};
use bt_layout::SeatId;
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use winit::window::WindowId;

/// A verdict the disk gives a file: there, not a folder, under the name the doors would use.
fn a_file(door_ready: &Path) -> bt_term::PathVerdict {
    bt_term::PathVerdict {
        exists: true,
        bytes: Some(7),
        door_ready: Some(door_ready.to_path_buf()),
        ..bt_term::PathVerdict::absent()
    }
}

/// **The window takes one path verdict** for the pane `seat` of tab `tab`, as a `MathReady`
/// turn hands it over.
fn the_window_takes_a_verdict(
    folio: &mut HeadlessFolio,
    tab: TabId,
    seat: SeatId,
    path: &Path,
    verdict: bt_term::PathVerdict,
) {
    let mut batch = vec![(
        ComputationId::from(1),
        MathWorkerResult {
            leaf: ShellAddress {
                window: WindowId::from(1_u64),
                leaf: LeafId { tab, seat },
            },
            completion: DecorationWorkerCompletion::VerifiedPath {
                path: path.to_path_buf(),
                verdict,
            },
        },
    )];
    folio
        .runtime()
        .apply_math_results(&mut batch, false)
        .expect("the window takes its answer");
}

/// The files `tab` has seen, with the witnesses that saw each.
fn seen(tab: &TabState) -> Vec<(PathBuf, Vec<(ActivityWitness, Sighting)>)> {
    tab.activity
        .activity_entries()
        .into_iter()
        .map(|entry| (entry.path.clone(), entry.witnesses()))
        .collect()
}

/// RED (T-05-RECENT-MODEL; PLANT `plant-05-08-P2.py`, the mention filed in the tab in front) —
/// **a printed name that becomes a file is a mention in the tab whose pane printed it, and in no
/// other tab**: the verdict lands for a pane of the tab behind, and the tab in front learns
/// nothing. The entry is the resolver's own spelling, from the pane that asked, and unread.
#[test]
fn a_mention_is_filed_in_the_tab_whose_pane_printed_it_and_no_other() {
    let mut folio = HeadlessFolio::with_tabs(
        "activity-mention-routed",
        vec![
            cross_tab(1, &["前 front"]),
            cross_tab(2, &["后 behind", "旁 beside"]),
        ],
        0,
    );
    let beside = folio.window.tabs[1].seats.terminals()[1];
    let printed = std::env::temp_dir()
        .join("src")
        .join("..")
        .join("笔记 notes.md");
    let resolved = std::env::temp_dir().join("笔记 notes.md");
    the_window_takes_a_verdict(&mut folio, TabId(2), beside, &printed, a_file(&resolved));

    assert!(
        seen(&folio.window.tabs[0]).is_empty(),
        "the tab in front saw nothing of another tab's pane"
    );
    let behind = seen(&folio.window.tabs[1]);
    assert_eq!(behind.len(), 1, "the tab behind saw one file: {behind:?}");
    let (path, witnesses) = &behind[0];
    assert_eq!(path, &resolved, "in the resolver's own spelling");
    assert!(
        matches!(
            witnesses.as_slice(),
            [(ActivityWitness::Mentioned, Sighting { pane: Some(pane), .. })] if *pane == beside
        ),
        "mentioned, by the pane that printed it: {witnesses:?}"
    );
    assert!(
        folio.window.tabs[1].activity.activity_entries()[0].unread,
        "and unread"
    );
}

/// RED (T-05-RECENT-MODEL) — **only a name that has just become a file is a mention**: a folder
/// is not a file, a "no" is not a mention, and a re-check of a name already linked mentions
/// nothing new; a name the disk first refused and then found is mentioned once, when found.
#[test]
fn only_a_name_that_has_just_become_a_file_is_mentioned() {
    let mut folio = HeadlessFolio::with_tabs(
        "activity-mention-once",
        vec![cross_tab(1, &["壳 shell"])],
        0,
    );
    let seat = folio.window.tabs[0].seats.terminals()[0];
    let folder = std::env::temp_dir().join("文件夹 folder");
    let folder_verdict = bt_term::PathVerdict {
        directory: true,
        ..a_file(&folder)
    };
    the_window_takes_a_verdict(&mut folio, TabId(1), seat, &folder, folder_verdict);
    let later = std::env::temp_dir().join("稍后 later.txt");
    the_window_takes_a_verdict(
        &mut folio,
        TabId(1),
        seat,
        &later,
        bt_term::PathVerdict::absent(),
    );
    assert!(
        seen(&folio.window.tabs[0]).is_empty(),
        "a folder and a refused name are not mentions"
    );

    the_window_takes_a_verdict(&mut folio, TabId(1), seat, &later, a_file(&later));
    let first = folio.window.tabs[0].activity.clone();
    assert_eq!(
        seen(&folio.window.tabs[0]).len(),
        1,
        "found, it is mentioned"
    );
    // A different verdict about the same linked name (its size moved) is a re-check, not news.
    let rechecked = bt_term::PathVerdict {
        bytes: Some(70),
        ..a_file(&later)
    };
    the_window_takes_a_verdict(&mut folio, TabId(1), seat, &later, rechecked);
    assert_eq!(
        folio.window.tabs[0].activity, first,
        "a re-check of a linked name mentions nothing"
    );
}

/// RED (T-05-RECENT-MODEL) — **the person's open is recorded as opened, by the preview pane it
/// landed on, and read**, through the document door and the picture door alike.
#[test]
fn the_persons_open_is_recorded_on_the_pane_it_landed_on() {
    let (tab, preview_seat) = tab_with_a_preview(1, Vec::new());
    let mut folio = HeadlessFolio::with_tabs("activity-open", vec![tab], 0);
    let surface = seat_of(TabId(1), preview_seat);
    let root = bt_testpath::temp_path("activity-open");
    std::fs::create_dir_all(&root).expect("the scratch folder");
    let document = root.join("说明 readme.md");
    std::fs::write(&document, "# 说明\n").expect("a document");
    let picture = root.join("截图 shot.png");
    std::fs::write(&picture, crate::test_support::png_bytes(2, 2)).expect("a picture");

    folio
        .runtime()
        .open_preview_file_on(surface, document.clone())
        .expect("the document opens");
    folio
        .runtime()
        .open_preview_onto(surface, picture.clone())
        .expect("the picture opens");

    let entries = folio.window.tabs[0].activity.activity_entries();
    let opened: Vec<(&Path, Option<Sighting>, bool)> = entries
        .iter()
        .map(|entry| (entry.path.as_path(), entry.opened, entry.unread))
        .collect();
    assert!(
        matches!(
            opened.as_slice(),
            [
                (p, Some(Sighting { pane: Some(a), .. }), false),
                (d, Some(Sighting { pane: Some(b), .. }), false),
            ] if *p == picture && *d == document && *a == preview_seat && *b == preview_seat
        ),
        "the picture, then the document, each opened on the preview pane and read: {opened:?}"
    );
    assert!(
        entries.iter().all(|entry| entry.mentioned.is_none()),
        "an open is not a mention"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// One file mentioned by the first pane of `tab`, at `at`.
fn mentioned_in(tab: &mut TabState, name: &str, at: SystemTime) {
    let pane = tab.seats.terminals()[0];
    tab.activity
        .note_mention(std::env::temp_dir().join(name), pane, at);
}

/// RED (T-05-RECENT-MODEL) — **a tab moved to another window keeps its model**, whole.
#[test]
fn a_tab_moved_to_another_window_keeps_its_model() {
    let mut moving = cross_tab(2, &["走 moving"]);
    mentioned_in(&mut moving, "随行 carried.md", SystemTime::now());
    let carried: TabActivity = moving.activity.clone();
    let folio = HeadlessFolio::with_tabs("activity-move", vec![cross_tab(1, &["留 staying"])], 0);
    let second = crate::headless::headless_window(
        &folio.app,
        crate::headless::HeadlessParts::new(&folio.app.gpu, 2, (1200, 800), 1.0, &folio.ledger),
        vec![moving, cross_tab(3, &["余 rest"])],
        0,
    );
    let mut application = HeadlessApplication::of(folio);
    application.folio.windows.insert(WindowId::from(2), second);

    application
        .folio
        .transfer_tab(TabId(2), WindowId::from(1))
        .expect("the move is answered");

    let into = application
        .folio
        .windows
        .get_mut(WindowId::from(1))
        .expect("the window it moved into");
    let arrived = into
        .tabs
        .iter()
        .find(|tab| tab.id == TabId(2))
        .expect("the tab arrived");
    assert_eq!(arrived.activity, carried, "with its model, whole");
    assert!(
        into.tabs
            .iter()
            .filter(|tab| tab.id != TabId(2))
            .all(|tab| tab.activity == TabActivity::default()),
        "and the tab already there learned nothing from it"
    );
}

/// RED (T-05-RECENT-MODEL) — **a closed tab drops its model**: the tab left standing keeps
/// exactly its own, and nothing in the window holds the closed tab's files.
#[test]
fn a_closed_tab_drops_its_model() {
    let mut kept = cross_tab(1, &["留 kept"]);
    let mut closing = cross_tab(2, &["关 closing"]);
    mentioned_in(&mut kept, "自己的 own.md", SystemTime::now());
    mentioned_in(&mut closing, "关掉的 closed.md", SystemTime::now());
    let own = kept.activity.clone();
    let mut folio = HeadlessFolio::with_tabs("activity-close", vec![kept, closing], 0);

    folio.runtime().close_tab(1).expect("the tab closes");

    assert_eq!(
        folio
            .window
            .tabs
            .iter()
            .map(|tab| tab.id)
            .collect::<Vec<_>>(),
        [TabId(1)],
        "the second tab is gone"
    );
    assert_eq!(
        folio.window.tabs[0].activity, own,
        "the tab left standing holds its own model and nothing of the closed tab's"
    );
}
