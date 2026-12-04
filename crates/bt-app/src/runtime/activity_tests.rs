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
    assert_eq!(
        seen(&folio.window.tabs[0]).len(),
        1,
        "found, it is mentioned"
    );
    // **Read, and not in front** — so a mention the re-check below wrongly made would show
    // whatever the clock's resolution: it would make the file unread again and bring it back to
    // the front, and neither depends on a moment moving.
    folio.window.tabs[0]
        .activity
        .note_person_open(later.clone(), None, SystemTime::UNIX_EPOCH);
    let after = std::env::temp_dir().join("之后 after.txt");
    the_window_takes_a_verdict(&mut folio, TabId(1), seat, &after, a_file(&after));
    let first = folio.window.tabs[0].activity.clone();
    let order = |tab: &TabState| -> Vec<(PathBuf, bool)> {
        tab.activity
            .activity_entries()
            .into_iter()
            .map(|entry| (entry.path.clone(), entry.unread))
            .collect()
    };
    assert_eq!(
        order(&folio.window.tabs[0]),
        [(after.clone(), true), (later.clone(), false)],
        "the fixture's own precondition: the found file read, and behind a newer one"
    );
    // A different verdict about the same linked name (its size moved) is a re-check, not news.
    let rechecked = bt_term::PathVerdict {
        bytes: Some(70),
        ..a_file(&later)
    };
    the_window_takes_a_verdict(&mut folio, TabId(1), seat, &later, rechecked);
    assert_eq!(
        order(&folio.window.tabs[0]),
        [(after, true), (later, false)],
        "a re-check of a linked name mentions nothing: still read, still behind"
    );
    assert_eq!(
        folio.window.tabs[0].activity, first,
        "and the model is as it was"
    );
}

/// RED (T-05-RECENT-MODEL fix round, review P2) — **a name that was a folder and is now a file is
/// news**: the previous verdict's file status is what is compared, not whether something was there.
#[test]
fn a_name_that_was_a_folder_and_is_now_a_file_is_mentioned() {
    let mut folio = HeadlessFolio::with_tabs(
        "activity-folder-to-file",
        vec![cross_tab(1, &["壳 shell"])],
        0,
    );
    let seat = folio.window.tabs[0].seats.terminals()[0];
    let name = std::env::temp_dir().join("变了 changed");
    let as_a_folder = bt_term::PathVerdict {
        directory: true,
        ..a_file(&name)
    };
    the_window_takes_a_verdict(&mut folio, TabId(1), seat, &name, as_a_folder);
    assert!(
        seen(&folio.window.tabs[0]).is_empty(),
        "a folder is no mention"
    );
    the_window_takes_a_verdict(&mut folio, TabId(1), seat, &name, a_file(&name));
    let entries = seen(&folio.window.tabs[0]);
    assert!(
        matches!(
            entries.as_slice(),
            [(path, witnesses)] if *path == name
                && matches!(witnesses.as_slice(), [(ActivityWitness::Mentioned, _)])
        ),
        "the same name, now a file, is mentioned once: {entries:?}"
    );
}

/// A tab of a shell and a preview pane, whose activity already holds one mention, and the scratch
/// folder its files are written in.
fn a_tab_that_has_seen_something(tag: &str) -> (HeadlessFolio, crate::PreviewSurface, PathBuf) {
    let (mut tab, preview_seat) = tab_with_a_preview(1, Vec::new());
    let shell = tab.seats.terminals()[0];
    let root = bt_testpath::temp_path(tag);
    std::fs::create_dir_all(&root).expect("the scratch folder");
    tab.activity
        .note_mention(root.join("先前 before.md"), shell, SystemTime::UNIX_EPOCH);
    let folio = HeadlessFolio::with_tabs(tag, vec![tab], 0);
    (folio, seat_of(TabId(1), preview_seat), root)
}

/// RED (T-05-RECENT-MODEL fix round, review P2) — **a page no surface admitted is no open**: a
/// page that is not on the disk lands the disk's refusal, and a page the pane could seat no engine
/// for (a headless window hosts none) opens nothing; either way the tab's activity — its files,
/// their witnesses, their read bits and their order — is exactly as it was.
#[test]
fn a_page_no_surface_admitted_leaves_the_activity_as_it_was() {
    let (mut folio, surface, root) = a_tab_that_has_seen_something("activity-page-refused");
    let before = folio.window.tabs[0].activity.clone();

    let missing = root.join("不在 missing.html");
    folio
        .runtime()
        .open_preview_onto(surface, missing)
        .expect("the refusal lands on the surface");
    assert_eq!(
        folio.window.tabs[0].activity, before,
        "a page refused by the disk opened nothing"
    );

    let page = root.join("页 page.html");
    std::fs::write(&page, "<p>页</p>").expect("a page");
    // The headless window answers the engine's seat with "no web engine": the open fails, and
    // what it is asked here is only what it left behind.
    let _no_seat = folio.runtime().open_preview_onto(surface, page.clone());
    assert!(
        folio.window.web.is_empty(),
        "the fixture's own precondition: no engine was seated"
    );
    assert_eq!(
        folio.window.tabs[0].activity, before,
        "a page no engine took opened nothing"
    );

    // A pane that holds a seat whose engine would not come up answers the open with its card:
    // the open is answered, and still nothing was opened.
    let crate::PreviewSurface::Seat(leaf) = surface else {
        unreachable!("the fixture's surface is a pane");
    };
    folio.window.web.insert(
        leaf,
        crate::webhost::WebSeat::shown_whose_engine_did_not_start(crate::webhost::WebBounds {
            x: 0,
            y: 0,
            width: 200,
            height: 200,
        }),
    );
    folio
        .runtime()
        .open_preview_onto(surface, page)
        .expect("the open is answered by the seat's card");
    assert_eq!(
        folio.window.tabs[0].activity, before,
        "a page whose engine did not start opened nothing"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// RED (T-05-RECENT-MODEL fix round, review P2) — **a page the surface admitted is an open of the
/// file a mention named, in one entry that the open reads**: the mention in the resolver's
/// door-ready spelling, the page in the disk's canonical one.
#[test]
fn a_mentioned_page_the_surface_admits_is_one_entry_and_read() {
    let (mut folio, surface, root) = a_tab_that_has_seen_something("activity-page-admitted");
    let crate::PreviewSurface::Seat(leaf) = surface else {
        unreachable!("the fixture's surface is a pane");
    };
    let page = root.join("说明 Page.html");
    std::fs::write(&page, "<p>说明</p>").expect("a page");
    let shell = folio.window.tabs[0].seats.terminals()[0];
    let door_ready = bt_platform::resolved_for_a_door(&page).expect("the page is on the disk");
    the_window_takes_a_verdict(&mut folio, TabId(1), shell, &page, a_file(&door_ready));
    // The pane already holds a page seat with no engine behind it, so the engine's own birth —
    // which a headless window cannot give — is not what is being asked.
    folio.window.web.insert(
        leaf,
        crate::webhost::WebSeat::shown_without_an_engine(crate::webhost::WebBounds {
            x: 0,
            y: 0,
            width: 200,
            height: 200,
        }),
    );

    folio
        .runtime()
        .open_preview_onto(surface, page)
        .expect("the page opens on the pane");

    let entries = folio.window.tabs[0].activity.activity_entries();
    assert_eq!(
        entries.len(),
        2,
        "the earlier file and the page: {entries:?}"
    );
    let opened = entries[0];
    assert!(
        opened.mentioned.is_some()
            && matches!(opened.opened, Some(Sighting { pane: Some(pane), .. }) if pane == leaf.seat),
        "one entry carries the mention and the open: {opened:?}"
    );
    assert!(!opened.unread, "and the open read it");
    let _ = std::fs::remove_dir_all(&root);
}

/// RED (T-05-RECENT-MODEL fix round, review P2; PLANT `plant-05-08-P10.py`) — **a document the
/// lane did not land is no open**: the document lane's own work can fail (here the window's frame
/// cannot be presented again, so the lane answers with an error), and a lane that answered with
/// an error leaves the tab's activity exactly as it was.
#[test]
fn a_document_the_lane_did_not_land_leaves_the_activity_as_it_was() {
    let (mut folio, surface, root) = a_tab_that_has_seen_something("activity-document-failed");
    let document = root.join("笔记 notes.md");
    std::fs::write(&document, "# 笔记").expect("a document");
    folio
        .runtime()
        .redraw()
        .expect("the window presents a frame");
    folio
        .window
        .last_presented_frame
        .as_mut()
        .expect("the window has presented a frame")
        .cells
        .pop();
    let before = folio.window.tabs[0].activity.clone();
    assert!(
        folio
            .runtime()
            .open_preview_file_on(surface, document)
            .is_err(),
        "the fixture's own precondition: the lane answers with an error"
    );
    assert_eq!(
        folio.window.tabs[0].activity, before,
        "a document the lane did not land opened nothing"
    );
    let _ = std::fs::remove_dir_all(&root);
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
