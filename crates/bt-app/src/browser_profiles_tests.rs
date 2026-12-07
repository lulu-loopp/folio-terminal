//! The person's browser profiles (0.5.0 T-05-BROWSER-PROFILES): where a pane's choice puts its
//! folder, what the map makes of it, and the records' one writer.

use super::*;
use bt_platform::{
    BLANK_ENVIRONMENT_CAP, EnvironmentAnswer, EnvironmentMap, FolderKey, MapAsk, PaneLeft,
};

/// An absolute web folder no test touches on disk: nothing here reads a file.
fn web_folder() -> PathBuf {
    std::env::temp_dir()
        .join("bt-browser-profiles")
        .join("Folio")
        .join("WebView2")
}

/// The data folder the web folder stands in.
fn data_folder() -> PathBuf {
    web_folder().parent().expect("a parent").to_path_buf()
}

fn quiet() -> EnvironmentAnswer {
    Box::new(|_| {})
}

/// A map with `request`'s environment up and one pane on it, answering the entry.
fn one_pane_on(map: &mut EnvironmentMap<u32>, request: &EnvironmentRequest) -> u64 {
    let Ok(MapAsk::Create(ticket)) = map.ask(request, quiet()) else {
        panic!("a creation call was expected for {}", request.profile());
    };
    let arrival = map.arrived(&ticket, Ok(7));
    let lifetime = arrival.lifetime.expect("the environment came up");
    assert!(map.attach_pane(request.profile(), lifetime));
    map.entry_id(request.profile()).expect("an entry")
}

fn browser_with(names: &[&str]) -> BrowserV1 {
    let mut browser = BrowserV1::default();
    for name in names {
        add_profile(&mut browser, name, 1_764_800_000, None).expect("a fresh name is taken");
    }
    browser
}

/// RED (plant P3) — **a named profile's folder is always directly inside
/// `BrowserProfiles\Named` under the data folder**, whatever id a file or a caller hands over: an
/// id is `p<number>` or it names no folder, so a path, a parent step or a drive never becomes
/// where an engine writes the person's cookies — or what a delete removes.
///
/// MUTATION (P3): `named_folder` joins any id — `..\..\Desktop` names a folder beside the data
/// folder.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_named_profiles_folder_is_always_inside_the_data_folder`.
#[test]
fn a_named_profiles_folder_is_always_inside_the_data_folder() {
    let root = named_profiles_root_beside(&web_folder()).expect("a root");
    assert_eq!(root, data_folder().join("BrowserProfiles").join("Named"));
    assert_eq!(named_folder(&root, "p3"), Some(root.join("p3")));
    for id in [
        r"..\..\Desktop",
        "../../Desktop",
        r"\\host\share",
        "/srv",
        "p1/../..",
        "p0",
        "p01",
        "",
        "school Canvas",
    ] {
        assert_eq!(named_folder(&root, id), None, "{id:?} named a folder");
        assert!(
            environment_request(
                &PaneProfile::Named(id.to_owned()),
                &web_folder(),
                ProfileKeeping::Folders,
                None
            )
            .is_err(),
            "{id:?} was asked for"
        );
    }
    let request = environment_request(
        &PaneProfile::Named("p3".into()),
        &web_folder(),
        ProfileKeeping::Folders,
        None,
    )
    .expect("a well-formed id is asked for");
    let data = FolderKey::of(&data_folder()).expect("absolute");
    let folder = FolderKey::of(request.folder()).expect("absolute");
    assert!(folder.overlaps(&data), "inside the data folder");
    assert_eq!(request.folder(), root.join("p3"));
    assert!(!request.endpoint(), "a named profile has no endpoint (Q34)");
    assert_eq!(request.record(), None, "a named profile is kept, not swept");
}

/// **The three kinds never share a folder**: Folio's own web folder, the Blank root and the named
/// root are three siblings, so the map's `FolderInUse` never refuses one kind for another.
#[test]
fn folios_own_a_blank_and_a_named_profile_are_three_folders_apart() {
    let own = environment_request(
        &PaneProfile::Own,
        &web_folder(),
        ProfileKeeping::Folders,
        None,
    )
    .expect("own");
    let blank = environment_request(
        &PaneProfile::Blank,
        &web_folder(),
        ProfileKeeping::Folders,
        None,
    )
    .expect("blank");
    let named = environment_request(
        &PaneProfile::Named("p1".into()),
        &web_folder(),
        ProfileKeeping::Folders,
        None,
    )
    .expect("p1");
    assert_eq!(own, EnvironmentRequest::own(web_folder()));
    let keys: Vec<FolderKey> = [&own, &blank, &named]
        .iter()
        .map(|request| FolderKey::of(request.folder()).expect("absolute"))
        .collect();
    for (index, key) in keys.iter().enumerate() {
        for other in &keys[index + 1..] {
            assert!(!key.overlaps(other), "{key:?} overlaps {other:?}");
        }
    }
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    for request in [&own, &blank, &named] {
        assert!(
            matches!(map.ask(request, quiet()), Ok(MapAsk::Create(_))),
            "{} was refused",
            request.profile()
        );
    }
}

/// RED (plant P2) — **the person's Blank pane is a Blank profile, gone with its pane**: a fresh
/// folder under the Blank root with its cleanup record (so a Folio that dies is cleaned up after at
/// the next start), no endpoint (only an agent's Blank has one, Q34), and on the map the last pane
/// leaving it starts its close — the browser ends and the folder is deleted (ticket 6).
///
/// MUTATION (P2): `environment_request` asks for the Blank's folder as a named profile — kept: its
/// last pane leaving is `LastOfKept`, and no record names it for the sweep.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_blank_panes_environment_goes_with_its_pane`.
#[test]
fn a_blank_panes_environment_goes_with_its_pane() {
    let request = environment_request(
        &PaneProfile::Blank,
        &web_folder(),
        ProfileKeeping::Folders,
        None,
    )
    .expect("blank");
    let BrowserProfile::Blank(id) = request.profile().clone() else {
        panic!("a Blank is asked for as {}", request.profile());
    };
    assert!(bt_platform::is_blank_id(&id), "{id:?}");
    let root = crate::webhost::blank_profiles_root_beside(&web_folder()).expect("a root");
    assert_eq!(request.folder(), root.join(&id));
    assert_eq!(
        request.record(),
        Some(bt_platform::blank_record_path(&root, &id).as_path())
    );
    assert!(!request.endpoint(), "the person's Blank opens no endpoint");
    assert_eq!(PaneProfile::of(&request), PaneProfile::Blank);

    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let entry = one_pane_on(&mut map, &request);
    assert_eq!(
        map.detach_pane(request.profile(), entry),
        PaneLeft::LastOfBlank,
        "the pane's close is the Blank's close"
    );
}

/// **Two Blank panes are two profiles; two panes on one named profile are one** (BMI §2): each
/// Blank asks for an id of its own, and a second pane on a named profile joins its environment.
#[test]
fn two_blanks_are_two_profiles_and_two_panes_on_one_named_profile_share_it() {
    let first = environment_request(
        &PaneProfile::Blank,
        &web_folder(),
        ProfileKeeping::Folders,
        None,
    )
    .expect("blank");
    let second = environment_request(
        &PaneProfile::Blank,
        &web_folder(),
        ProfileKeeping::Folders,
        None,
    )
    .expect("blank");
    assert_ne!(first.profile(), second.profile(), "one Blank per pane");
    assert_ne!(first.folder(), second.folder());

    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let named = environment_request(
        &PaneProfile::Named("p2".into()),
        &web_folder(),
        ProfileKeeping::Folders,
        None,
    )
    .expect("p2");
    let entry = one_pane_on(&mut map, &named);
    assert!(
        matches!(map.ask(&named, quiet()), Ok(MapAsk::Answer(_))),
        "the second pane is answered with the first one's environment"
    );
    let lifetime = map.environment(named.profile()).expect("live").1;
    assert!(map.attach_pane(named.profile(), lifetime));
    assert_eq!(
        map.detach_pane(named.profile(), entry),
        PaneLeft::Others(1),
        "closing one leaves the other running"
    );
    assert_eq!(
        map.detach_pane(named.profile(), entry),
        PaneLeft::LastOfKept
    );
}

/// **Blank ids are plain and never repeat in a run.**
#[test]
fn blank_ids_are_plain_names_and_never_repeat() {
    let ids: std::collections::BTreeSet<String> = (0..64).map(|_| mint_blank_id()).collect();
    assert_eq!(ids.len(), 64);
    assert!(ids.iter().all(|id| bt_platform::is_blank_id(id)), "{ids:?}");
}

/// **A name is trimmed, held to what a record takes, and never another profile's** (letter case
/// aside); a rename may keep its own name in other letters; ids count up and are never reused.
#[test]
fn names_are_trimmed_unique_and_ids_never_reused() {
    let mut browser = BrowserV1::default();
    assert_eq!(
        add_profile(&mut browser, "  school Canvas  ", 1, None),
        Ok("p1".to_owned())
    );
    assert_eq!(browser.profiles[0].name, "school Canvas");
    assert_eq!(
        add_profile(&mut browser, "SCHOOL canvas", 2, None),
        Err(AddProfileRefusal::Name(ProfileNameRefusal::Taken))
    );
    assert_eq!(
        add_profile(&mut browser, "   ", 2, None),
        Err(AddProfileRefusal::Name(ProfileNameRefusal::Missing))
    );
    assert_eq!(
        add_profile(&mut browser, "a\nb", 2, None),
        Err(AddProfileRefusal::Name(ProfileNameRefusal::Malformed))
    );
    assert_eq!(
        add_profile(&mut browser, &"x".repeat(65), 2, None),
        Err(AddProfileRefusal::Name(ProfileNameRefusal::Malformed))
    );
    assert_eq!(
        add_profile(&mut browser, "work", 3, None),
        Ok("p2".to_owned())
    );
    assert_eq!(rename_profile(&mut browser, "p1", "School CANVAS"), Ok(()));
    assert_eq!(browser.profiles[0].name, "School CANVAS");
    assert_eq!(
        rename_profile(&mut browser, "p1", "Work"),
        Err(ProfileNameRefusal::Taken)
    );
    browser.profiles.retain(|record| record.id != "p2");
    assert_eq!(
        add_profile(&mut browser, "work", 4, None),
        Ok("p3".to_owned()),
        "a deleted profile's number is never handed out again"
    );
    let full = &mut BrowserV1 {
        profiles: Vec::new(),
        minted: u64::MAX,
        retired_stores: Vec::new(),
        social_sites: bt_persist::social_sites_seed(),
    };
    assert_eq!(
        add_profile(full, "late", 5, None),
        Err(AddProfileRefusal::NoNumber)
    );
}

/// **Marking a profile social turns *Ask before acting* on with it** (BMI §2); unmarking leaves
/// it; each setter answers whether anything changed; the flags are what the doors read.
#[test]
fn a_social_mark_brings_ask_before_acting_and_the_doors_read_both() {
    let mut browser = browser_with(&["my Xiaohongshu", "school Canvas"]);
    assert_eq!(profile_flags(&browser, "p1"), Some(ProfileFlags::default()));
    assert!(set_social(&mut browser, "p1", true));
    assert_eq!(
        profile_flags(&browser, "p1"),
        Some(ProfileFlags {
            ask_before_acting: true,
            social: true,
        })
    );
    assert!(!set_social(&mut browser, "p1", true), "nothing changed");
    assert!(set_social(&mut browser, "p1", false));
    assert_eq!(
        profile_flags(&browser, "p1"),
        Some(ProfileFlags {
            ask_before_acting: true,
            social: false,
        }),
        "unmarking leaves the person's own answer"
    );
    assert!(set_ask_before_acting(&mut browser, "p1", false));
    assert!(!set_ask_before_acting(&mut browser, "p1", false));
    assert!(set_ask_before_acting(&mut browser, "p2", true));
    assert_eq!(profile_flags(&browser, "p9"), None);
    assert!(mark_used(&mut browser, "p2", 42));
    assert!(!mark_used(&mut browser, "p2", 42));
    assert_eq!(browser.profiles[1].used, 42);
}

// ── Between a press and the file (Codex review of the branch, P1) ──────────────────────────────

/// **A test's door to the profiles' folders**: Folio's own web folder under a scratch folder of
/// the test's own, a remover the test answers, and a count of the loop's wakes. The scratch
/// folder goes with the rig.
struct Rig {
    folders: ProfileFolders,
    removals: HeldRemovals,
    woken: Arc<std::sync::atomic::AtomicUsize>,
    root: PathBuf,
}

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn rig(tag: &str) -> Rig {
    let root = bt_testpath::temp_path(tag);
    let removals = HeldRemovals::default();
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let folders = ProfileFolders::new(
        Some(root.join("Folio").join("WebView2")),
        ProfileKeeping::Folders,
        Box::new(removals.clone()),
        {
            let woken = Arc::clone(&woken);
            move || {
                woken.fetch_add(1, Ordering::SeqCst);
            }
        },
    );
    Rig {
        folders,
        removals,
        woken,
        root,
    }
}

impl Rig {
    /// The folder the named profile `id` has under this rig's scratch folder — what a delete may
    /// remove, and nothing else.
    fn named(&self, id: &str) -> PathBuf {
        self.root
            .join("Folio")
            .join("BrowserProfiles")
            .join("Named")
            .join(id)
    }

    /// One turn, the file holding `on_disk`, nothing of any window on a profile, the platform
    /// answering `platform`.
    fn turn(
        &self,
        browser: &mut BrowserV1,
        on_disk: &BrowserV1,
        write_refused: bool,
        rows: &mut ProfileRows,
        platform: &PlatformAnswers<'_>,
    ) -> ProfilesMoved {
        advance_browser_profiles(
            browser,
            on_disk,
            write_refused,
            rows,
            &self.folders,
            &|_| false,
            platform,
        )
    }
}

/// The platform's answer where no browser of any profile runs.
fn nothing_runs(_: &BrowserProfile) -> Result<(), RemovalRefusal> {
    Ok(())
}

const FREE: PlatformAnswers<'static> = PlatformAnswers {
    may_remove: &nothing_runs,
    retire: &nothing_runs,
};

fn window() -> winit::window::WindowId {
    winit::window::WindowId::from(7_u64)
}

fn page() -> crate::LeafId {
    crate::LeafId {
        tab: crate::TabId(3),
        seat: bt_layout::SeatId(1),
    }
}

/// The state the records give `id`.
fn profile_state_in(browser: &BrowserV1, id: &str) -> Option<BrowserProfileStateV1> {
    state_on_file(browser, id)
}

/// RED (Codex review of the branch, P1; plant P5) — **an add's number is in the file before
/// anything opens on it**: the press stores the record `Reserving` with its number taken, and it
/// is in no page's list; a turn before the write lands moves nothing; once the file holds the
/// reservation the record is `Ready`, and only then are its form and its page told — the page
/// moves to a profile the file names.
///
/// MUTATION (P5): answer the add at the press, as the build before this round did — the page
/// moves onto a number the file may never hold.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::an_adds_number_is_in_the_file_before_anything_opens_on_it`.
#[test]
fn an_adds_number_is_in_the_file_before_anything_opens_on_it() {
    let rig = rig("bt-app-profile-add");
    let mut browser = BrowserV1::default();
    let mut rows = ProfileRows::default();
    assert_eq!(
        rows.begin_add(
            &mut browser,
            "school Canvas",
            1,
            (window(), Some(page())),
            true,
            ProfileKeeping::Folders,
        ),
        Ok(true)
    );
    assert_eq!(browser.minted, 1);
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Reserving)
    );
    assert!(rows.add_is_out());
    assert_eq!(
        profile_list(&browser, true).len(),
        3,
        "Folio, Blank, New profile… — not the reservation"
    );
    assert_eq!(
        rows.begin_add(
            &mut browser,
            "work",
            1,
            (window(), None),
            true,
            ProfileKeeping::Folders
        ),
        Ok(false),
        "one add at a time"
    );

    let moved = rig.turn(&mut browser, &BrowserV1::default(), false, &mut rows, &FREE);
    assert!(
        moved.added.is_none() && !moved.records_changed,
        "the write is on its way"
    );
    assert!(rows.add_is_out());

    let on_disk = browser.clone();
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert_eq!(moved.added, Some((window(), Some(page()), "p1".to_owned())));
    assert!(moved.records_changed, "the record is stored ready");
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Ready)
    );
    assert!(!rows.add_is_out());
    assert!(
        profile_list(&browser, true)
            .iter()
            .any(|(item, _)| *item == ProfileListItem::Open(PaneProfile::Named("p1".into()))),
        "and now the list offers it"
    );
}

/// RED (Codex review of the branch, P1) — **a refused write takes the reservation back out**: the
/// record goes, the form's row says settings could not be saved, and the number is not handed out
/// again in this run — and since no folder was ever opened on it, nothing on disk names it.
///
/// MUTATION: keep the record when the write was refused — a profile the file never held is
/// offered, and opened on.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_refused_write_takes_the_reservation_back_out`.
#[test]
fn a_refused_write_takes_the_reservation_back_out() {
    let rig = rig("bt-app-profile-refused-add");
    let mut browser = BrowserV1::default();
    let mut rows = ProfileRows::default();
    rows.begin_add(
        &mut browser,
        "school Canvas",
        1,
        (window(), Some(page())),
        true,
        ProfileKeeping::Folders,
    )
    .expect("a fresh name");
    let moved = rig.turn(&mut browser, &BrowserV1::default(), true, &mut rows, &FREE);
    assert_eq!(moved.added, None, "no page moves");
    assert_eq!(
        moved.add_refused,
        Some((window(), AddProfileRefusal::NotWritten))
    );
    assert!(moved.records_changed);
    assert!(browser.profiles.is_empty(), "the reservation is gone");
    assert!(!rows.add_is_out());
    assert_eq!(
        AddProfileRefusal::NotWritten.text(),
        crate::i18n::Text::BrowserProfileAddNotWritten.text()
    );
    assert_eq!(
        add_profile(&mut browser, "school Canvas", 2, None),
        Ok("p2".to_owned()),
        "its number is not handed out again"
    );
    assert!(
        rig.removals.folders().is_empty(),
        "and no folder was ever asked about"
    );
}

/// RED (Codex review of the branch, P1) — **a start that finds a reservation the file holds makes
/// it ready**: the person's add stood, whatever happened to the Folio that made it; one the file
/// does not hold is left for its own add's turn.
///
/// MUTATION: skip reservations nobody's add is waiting for — a profile the person added is never
/// offered.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_start_that_finds_a_reservation_the_file_holds_makes_it_ready`.
#[test]
fn a_start_that_finds_a_reservation_the_file_holds_makes_it_ready() {
    let rig = rig("bt-app-profile-restart-add");
    let mut browser = BrowserV1::default();
    add_profile(&mut browser, "school Canvas", 1, None).expect("a fresh name");
    let on_disk = browser.clone();
    let mut rows = ProfileRows::default();
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert!(moved.records_changed);
    assert_eq!(moved.added, None, "no form and no page wait for it");
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Ready)
    );
}

/// RED (Codex review of the branch, P1) — **a Folio that does not write `settings.json` adds and
/// deletes nothing, and opens no named profile**: the add is refused before anything is stored,
/// a delete only says why on its line, and its list offers Folio's own and Blank alone — the
/// writer, which decides a delete, could never ask this Folio's browsers.
///
/// MUTATION: offer the named profiles in every Folio — a second Folio holds a browser over a
/// folder the first one removes.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_folio_that_does_not_write_adds_deletes_and_opens_no_named_profile`.
#[test]
fn a_folio_that_does_not_write_adds_deletes_and_opens_no_named_profile() {
    let mut browser = browser_with(&["school Canvas"]);
    browser.profiles[0].state = BrowserProfileStateV1::Ready;
    let mut rows = ProfileRows::default();
    let mut scratch = browser.clone();
    assert_eq!(
        rows.begin_add(
            &mut scratch,
            "work",
            1,
            (window(), None),
            false,
            ProfileKeeping::Folders
        ),
        Err(AddProfileRefusal::NotThisFolio)
    );
    assert!(!rows.add_is_out());
    rows.ask_delete("p1", false);
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::NotThisFolio));
    assert!(rows.deletes.is_empty(), "nothing is decided");
    let items: Vec<ProfileListItem> = profile_list(&browser, false)
        .into_iter()
        .map(|(item, _)| item)
        .collect();
    assert_eq!(
        items,
        vec![
            ProfileListItem::Open(PaneProfile::Own),
            ProfileListItem::Open(PaneProfile::Blank),
        ]
    );
    rows.forget_passing_notes();
    assert_eq!(
        rows.line_note("p1"),
        None,
        "the next press takes the line away"
    );
}

/// What the platform was asked, in order: `may_remove` and `retire`, each with its profile's id.
type Asked = std::cell::RefCell<Vec<(&'static str, String)>>;

fn named_id(profile: &BrowserProfile) -> String {
    match profile {
        BrowserProfile::Named(id) => id.clone(),
        other => panic!("only a named profile is asked about: {other}"),
    }
}

/// RED (Codex review of the branch, P1; plants P1 and P6) — **a delete is marked, then the
/// environment retired, then the folder removed, and the record goes last**: the press decides
/// nothing; the turn asks the platform and marks the record `Removing`, which takes it out of
/// every list; nothing is retired or removed until the file holds the mark; then the platform
/// retires the environment and the exact folder under the profile's root is asked for, once; the
/// record stays until the removal answers, and goes when it does.
///
/// MUTATION (P1): skip `may_remove` at the mark — a running profile is marked. MUTATION (P6):
/// take the record at the mark — the record is gone while its folder is still there.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_delete_is_marked_then_retired_then_removed_and_the_record_goes_last`.
#[test]
fn a_delete_is_marked_then_retired_then_removed_and_the_record_goes_last() {
    let rig = rig("bt-app-profile-delete");
    let mut browser = browser_with(&["school Canvas", "work"]);
    for record in &mut browser.profiles {
        record.state = BrowserProfileStateV1::Ready;
    }
    let mut rows = ProfileRows::default();
    let asked = Asked::default();
    let platform = PlatformAnswers {
        may_remove: &|profile| {
            asked.borrow_mut().push(("may_remove", named_id(profile)));
            Ok(())
        },
        retire: &|profile| {
            asked.borrow_mut().push(("retire", named_id(profile)));
            Ok(())
        },
    };
    rows.ask_delete("p1", true);
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Ready),
        "the press decides nothing"
    );

    let on_disk = browser.clone();
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &platform);
    assert!(moved.records_changed, "the mark is stored");
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Removing)
    );
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::Deleting));
    assert_eq!(*asked.borrow(), vec![("may_remove", "p1".to_owned())]);
    assert!(
        rig.removals.folders().is_empty(),
        "nothing goes before the file holds the mark"
    );
    assert!(
        !profile_list(&browser, true)
            .iter()
            .any(|(item, _)| *item == ProfileListItem::Open(PaneProfile::Named("p1".into()))),
        "nothing opens on it from now on"
    );

    let on_disk = browser.clone();
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &platform);
    assert!(
        !moved.records_changed,
        "the record stays while its folder is removed"
    );
    assert_eq!(
        *asked.borrow(),
        vec![("may_remove", "p1".to_owned()), ("retire", "p1".to_owned())]
    );
    assert_eq!(
        rig.removals.folders(),
        vec![rig.named("p1")],
        "the exact folder"
    );
    assert!(
        rig.named("p1").starts_with(&rig.root),
        "under the test's own folder"
    );
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &platform);
    assert!(!moved.records_changed);
    assert_eq!(rig.removals.folders().len(), 1, "begun once");
    rows.ask_delete("p1", true);
    let _ = rig.turn(&mut browser, &on_disk, false, &mut rows, &platform);
    assert_eq!(
        rig.removals.folders().len(),
        1,
        "a press while it is out begins nothing"
    );

    std::fs::create_dir_all(rig.named("p1").join("EBWebView")).expect("its folder");
    let woken = rig.woken.load(Ordering::SeqCst);
    rig.removals.finish(None);
    assert!(
        rig.woken.load(Ordering::SeqCst) > woken,
        "the answer wakes the loop"
    );
    assert!(!rig.named("p1").exists());
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &platform);
    assert!(moved.records_changed);
    assert_eq!(
        profile_state_in(&browser, "p1"),
        None,
        "the record goes last"
    );
    assert_eq!(rows.line_note("p1"), None);
    assert_eq!(
        profile_state_in(&browser, "p2"),
        Some(BrowserProfileStateV1::Ready),
        "the other stays"
    );
    assert!(rig.named("p2").starts_with(&rig.root));
}

/// RED (Codex review of the branch, P1) — **a profile a page of any window is on, or whose browser
/// runs, is not deleted**: refused at the mark with the line saying why and the record as it was;
/// and a browser that came up between the mark and the file holding it — the platform refusing
/// the retirement — puts the profile back, said the same way, with nothing removed.
///
/// MUTATION: ask only the platform at the mark — a page in another window, whose engine has not
/// come up, loses its profile's folder.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_profile_open_anywhere_or_running_is_not_deleted`.
#[test]
fn a_profile_open_anywhere_or_running_is_not_deleted() {
    let rig = rig("bt-app-profile-in-use");
    let mut browser = browser_with(&["school Canvas"]);
    browser.profiles[0].state = BrowserProfileStateV1::Ready;
    let before = browser.clone();
    let mut rows = ProfileRows::default();

    rows.ask_delete("p1", true);
    let moved = advance_browser_profiles(
        &mut browser,
        &before,
        false,
        &mut rows,
        &rig.folders,
        &|id| id == "p1",
        &FREE,
    );
    assert!(!moved.records_changed);
    assert_eq!(browser, before, "a page in some window is on it");
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::InUse));

    rows.forget_passing_notes();
    rows.ask_delete("p1", true);
    let running = PlatformAnswers {
        may_remove: &|_| Err(RemovalRefusal::BrowserRunning),
        retire: &|_| Err(RemovalRefusal::BrowserRunning),
    };
    let _ = rig.turn(&mut browser, &before, false, &mut rows, &running);
    assert_eq!(browser, before, "its browser runs");
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::InUse));

    rows.ask_delete("p1", true);
    let _ = rig.turn(&mut browser, &before, false, &mut rows, &FREE);
    let on_disk = browser.clone();
    let started = PlatformAnswers {
        may_remove: &|_| Ok(()),
        retire: &|_| Err(RemovalRefusal::InUse { panes: 1 }),
    };
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &started);
    assert!(moved.records_changed);
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Ready),
        "put back"
    );
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::InUse));
    assert!(rig.removals.folders().is_empty(), "nothing removed");
}

/// RED (Codex review of the branch, second pass, item 3) — **a deletion a start finds, on a launch
/// that names no folder, keeps its record and says why**: the local application-data folder is
/// missing from this launch while `settings.json` loads, so nothing names the profile's folder —
/// which an earlier launch may have made. The record is all that remembers it: it stays marked,
/// its line says the folder could not be found, nothing is removed, and a later start that names
/// the folder begins its removal.
///
/// MUTATION: count a folder nobody can name as removed (the first pass's `gone`) — the record
/// is dropped and the folder an earlier launch made is never removed.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_deletion_found_where_no_folder_is_named_keeps_its_record`.
#[test]
fn a_deletion_found_where_no_folder_is_named_keeps_its_record() {
    let removals = HeldRemovals::default();
    let unnamed = ProfileFolders::new(
        None,
        ProfileKeeping::Folders,
        Box::new(removals.clone()),
        || {},
    );
    let mut browser = browser_with(&["school Canvas"]);
    browser.profiles[0].state = BrowserProfileStateV1::Removing;
    let on_disk = browser.clone();
    let mut rows = ProfileRows::default();
    let turn = |browser: &mut BrowserV1, rows: &mut ProfileRows, folders: &ProfileFolders| {
        advance_browser_profiles(browser, &on_disk, false, rows, folders, &|_| false, &FREE)
    };

    let moved = turn(&mut browser, &mut rows, &unnamed);
    assert!(!moved.records_changed, "nothing is forgotten");
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Removing),
        "the record survives the start"
    );
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::FolderNotFound));
    assert!(
        removals.folders().is_empty(),
        "nothing is asked to be removed"
    );
    let _ = turn(&mut browser, &mut rows, &unnamed);
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Removing)
    );
    rows.ask_delete("p1", true);
    let _ = turn(&mut browser, &mut rows, &unnamed);
    assert_eq!(
        rows.line_note("p1"),
        Some(ProfileNote::FolderNotFound),
        "Delete asks again, and is told the same"
    );

    // A later start whose environment names the folder.
    let rig = rig("bt-app-profile-folder-named-later");
    let mut rows = ProfileRows::default();
    let _ = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert_eq!(rig.removals.folders(), vec![rig.named("p1")]);
}

/// RED (Codex review of the branch, P1) — **a folder that could not be removed keeps its record,
/// says so, and `Delete` begins it again**: the record stays `Removing` and out of every list, no
/// turn begins it again by itself, a press does — and a removal whose worker ended without an
/// answer (a panic, a worker that could not start) is the same failure, never one left out for
/// good.
///
/// MUTATION: take the record on any answer — a folder left on disk names no profile, and nothing
/// ever removes it.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_folder_left_keeps_its_record_and_delete_begins_it_again`.
#[test]
fn a_folder_left_keeps_its_record_and_delete_begins_it_again() {
    let rig = rig("bt-app-profile-folder-left");
    let mut browser = browser_with(&["school Canvas"]);
    browser.profiles[0].state = BrowserProfileStateV1::Removing;
    let on_disk = browser.clone();
    let mut rows = ProfileRows::default();

    let _ = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert_eq!(
        rig.removals.folders(),
        vec![rig.named("p1")],
        "a start begins it again"
    );
    rig.removals.finish(Some("access is denied"));
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert!(!moved.records_changed);
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Removing)
    );
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::FolderLeft));
    assert!(
        profile_list(&browser, true).len() == 3,
        "still offered nowhere"
    );
    let _ = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert!(
        rig.removals.folders().is_empty(),
        "not begun again by itself"
    );

    rows.ask_delete("p1", true);
    let _ = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert_eq!(
        rig.removals.folders(),
        vec![rig.named("p1")],
        "Delete begins it again"
    );
    rig.removals.abandon();
    let _ = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert_eq!(
        rows.line_note("p1"),
        Some(ProfileNote::FolderLeft),
        "an answer that never came"
    );

    rows.ask_delete("p1", true);
    let _ = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    rig.removals.finish(None);
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert!(moved.records_changed);
    assert!(browser.profiles.is_empty(), "gone at last");
}

/// RED (Codex review of the branch, P1) — **a mark the file refused puts the profile back**: the
/// record is what the file holds again, its line says settings could not be saved, and nothing
/// was retired or removed.
///
/// MUTATION: begin the removal at the mark — the folder goes while the file still names the
/// profile ready.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_mark_the_file_refused_puts_the_profile_back`.
#[test]
fn a_mark_the_file_refused_puts_the_profile_back() {
    let rig = rig("bt-app-profile-mark-refused");
    let mut browser = browser_with(&["school Canvas"]);
    browser.profiles[0].state = BrowserProfileStateV1::Ready;
    let on_disk = browser.clone();
    let mut rows = ProfileRows::default();
    rows.ask_delete("p1", true);
    let _ = rig.turn(&mut browser, &on_disk, true, &mut rows, &FREE);
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Removing),
        "a refusal of a write before the mark is not the mark's"
    );
    let moved = rig.turn(&mut browser, &on_disk, true, &mut rows, &FREE);
    assert!(moved.records_changed);
    assert_eq!(
        profile_state_in(&browser, "p1"),
        Some(BrowserProfileStateV1::Ready)
    );
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::NotWritten));
    assert!(rig.removals.folders().is_empty());
}

/// **A deleted profile's folder is removed, and one that was never made is no error**: a profile
/// no pane opened on has no folder yet.
#[test]
fn a_deleted_profiles_folder_is_removed_and_a_missing_one_is_no_error() {
    let folder = bt_testpath::temp_path("bt-app-profile-folder");
    std::fs::create_dir_all(folder.join("EBWebView").join("Default")).expect("a folder");
    std::fs::write(
        folder.join("EBWebView").join("Default").join("Cookies"),
        b"x",
    )
    .expect("a file");
    let removed = bt_platform::spawn_at_priority(
        "profile-folder-test",
        bt_platform::ThreadPriority::BelowNormal,
        {
            let folder = folder.clone();
            move |worker| {
                (
                    remove_folder(worker, &folder).is_ok(),
                    remove_folder(worker, &folder).is_ok(),
                )
            }
        },
    )
    .expect("a worker")
    .join()
    .expect("no panic");
    assert_eq!(removed, (true, true));
    assert!(!folder.exists());
}

// ── A Mac's stores through `settings.json` (0.5.0 T-05-BROWSER-PROFILES-MACOS, Codex review) ──

const STORE_A: &str = "6f1c2a3b-4d5e-4f60-8a7b-9c0d1e2f3a4b";

/// The mint a test's stores take: always the same UUID, so the file can be held to it.
fn mint_a() -> Option<String> {
    Some(STORE_A.to_owned())
}

const STORES: ProfileKeeping = ProfileKeeping::Stores { mint: mint_a };

/// A rig whose profiles are stores, removed by the test's hand.
fn store_rig(tag: &str) -> Rig {
    let root = bt_testpath::temp_path(tag);
    let removals = HeldRemovals::default();
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let folders = ProfileFolders::new(
        Some(root.join("Folio").join("WebKit")),
        STORES,
        Box::new(removals.clone()),
        || {},
    );
    Rig {
        folders,
        removals,
        woken,
        root,
    }
}

/// RED (Codex review of ticket 14, item 6) — **a Mac's add carries its store in the first write**:
/// the reservation the file is asked to hold already names the profile's minted store, so the
/// profile never exists on disk without one.
///
/// MUTATION: mint the store only once the file holds the reservation — the first persisted
/// reservation has none.
#[test]
fn a_macs_add_carries_its_store_in_the_first_reservation() {
    let mut browser = BrowserV1::default();
    let mut rows = ProfileRows::default();
    assert_eq!(
        rows.begin_add(&mut browser, "work", 1, (window(), None), true, STORES),
        Ok(true)
    );
    let record = &browser.profiles[0];
    assert_eq!(record.state, BrowserProfileStateV1::Reserving);
    assert_eq!(record.store.as_deref(), Some(STORE_A));
}

/// RED (Codex review of ticket 14, item 6) — **a profile carried without a store opens through
/// the store it is given in the file**: the page's ask gives the record a minted store and moves
/// nothing; a turn whose file does not hold it yet moves nothing; the turn the file holds it moves
/// the page, and the profile then asks for that store. A refused write takes the store back out
/// and the line says so.
///
/// MUTATION: move the page at the ask — it opens on a store the file never held.
#[test]
fn a_profile_without_a_store_opens_through_the_store_the_file_holds() {
    let rig = store_rig("bt-app-profile-allocation");
    let mut browser = browser_with(&["school Canvas"]);
    browser.profiles[0].state = BrowserProfileStateV1::Ready;
    let on_disk_before = browser.clone();
    let mut rows = ProfileRows::default();
    assert_eq!(named_store_of(&browser, "p1"), Ok(None));
    let choice = rows.note_choice(page());
    assert!(rows.begin_store_allocation(&mut browser, "p1", (window(), page(), choice), STORES));
    assert_eq!(browser.profiles[0].store.as_deref(), Some(STORE_A));
    let waiting = rig.turn(&mut browser, &on_disk_before, false, &mut rows, &FREE);
    assert!(
        waiting.allocated.is_empty(),
        "the file does not hold it yet"
    );
    assert!(rows.allocation_is_out("p1"));
    let on_disk = browser.clone();
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert_eq!(moved.allocated, [(window(), page(), String::from("p1"))]);
    assert!(!rows.allocation_is_out("p1"));
    let request = environment_request(
        &PaneProfile::Named("p1".into()),
        &web_folder(),
        STORES,
        named_store_of(&browser, "p1").expect("not retired"),
    )
    .expect("the profile asks for its store");
    assert_eq!(request.store(), Some(STORE_A));

    let mut refused = browser_with(&["home"]);
    refused.profiles[0].state = BrowserProfileStateV1::Ready;
    let file = refused.clone();
    let mut rows = ProfileRows::default();
    let choice = rows.note_choice(page());
    assert!(rows.begin_store_allocation(&mut refused, "p1", (window(), page(), choice), STORES));
    let moved = rig.turn(&mut refused, &file, true, &mut rows, &FREE);
    assert!(moved.allocated.is_empty());
    assert_eq!(refused.profiles[0].store, None, "the store goes back out");
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::NotWritten));
}

/// RED (Codex review of ticket 14, item 5) — **a deleted profile's store is retired in the write
/// that takes its record out, and a stale record naming it is never opened**: the deletion's
/// answer takes the record and retires its store; a restored copy of the file that still has the
/// record `Ready` is refused before any store is asked for, offered in no ⌄ list, and its line
/// says its store could not be found.
///
/// MUTATION: drop the retirement from the deletion's answer — the restored record opens, and
/// WebKit makes a new, empty store under the removed identifier.
#[test]
fn a_restored_record_naming_a_retired_store_is_refused_and_no_store_is_made() {
    let rig = store_rig("bt-app-profile-retired");
    let mut browser = browser_with(&["school Canvas"]);
    browser.profiles[0].state = BrowserProfileStateV1::Ready;
    browser.profiles[0].store = Some(STORE_A.to_owned());
    let stale = browser.clone();
    let mut rows = ProfileRows::default();
    rows.ask_delete("p1", true);
    let on_disk = browser.clone();
    rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    let marked = browser.clone();
    rig.turn(&mut browser, &marked, false, &mut rows, &FREE);
    assert_eq!(
        rig.removals.held_remains(),
        [ProfileRemains::Store(STORE_A.to_owned())]
    );
    rig.removals.finish(None);
    let moved = rig.turn(&mut browser, &marked, false, &mut rows, &FREE);
    assert!(moved.records_changed);
    assert!(browser.profiles.is_empty());
    assert!(browser.is_retired(STORE_A), "retired in the same write");

    let mut restored = BrowserV1 {
        retired_stores: browser.retired_stores.clone(),
        ..stale
    };
    assert!(named_store_of(&restored, "p1").is_err(), "never opened");
    assert!(
        !profile_list(&restored, true)
            .iter()
            .any(|(item, _)| *item == ProfileListItem::Open(PaneProfile::Named("p1".into()))),
        "offered in no list"
    );
    let mut rows = ProfileRows::default();
    let file = restored.clone();
    rig.turn(&mut restored, &file, false, &mut rows, &FREE);
    assert_eq!(rows.line_note("p1"), Some(ProfileNote::FolderNotFound));
    let _ = &rig.woken;
}

/// RED (Codex's second pass on ticket 14, items 1 and 3) — **every page that chooses a profile
/// whose store is on its way waits for the same write, and only a page's latest choice moves it**:
/// a second choice — the same page, then another — joins the write; the turn the file holds the
/// store moves each page whose choice is still its latest, never one that chose again since; a
/// refused write takes the store back out and moves no page.
///
/// MUTATION: open a store the loaded records hold without asking the file (`begin_store_allocation`
/// answering a store already given with nothing to wait for) — the second choice opens a store a
/// refused write takes back.
#[test]
fn every_choice_of_a_store_on_its_way_waits_for_the_file_and_only_the_latest_moves() {
    let rig = store_rig("bt-app-profile-allocation-waiters");
    let other = crate::LeafId {
        tab: crate::TabId(4),
        seat: bt_layout::SeatId(1),
    };
    let mut browser = browser_with(&["school Canvas"]);
    browser.profiles[0].state = BrowserProfileStateV1::Ready;
    let before = browser.clone();
    let mut rows = ProfileRows::default();
    let first = rows.note_choice(page());
    assert!(rows.begin_store_allocation(&mut browser, "p1", (window(), page(), first), STORES));
    let again = rows.note_choice(page());
    assert!(!rows.begin_store_allocation(&mut browser, "p1", (window(), page(), again), STORES));
    let beside = rows.note_choice(other);
    assert!(!rows.begin_store_allocation(&mut browser, "p1", (window(), other, beside), STORES));
    let held = rig.turn(&mut browser, &before, false, &mut rows, &FREE);
    assert!(
        held.allocated.is_empty(),
        "nothing moves while the write is held"
    );
    let on_disk = browser.clone();
    let moved = rig.turn(&mut browser, &on_disk, false, &mut rows, &FREE);
    assert_eq!(
        moved.allocated,
        [
            (window(), page(), String::from("p1")),
            (window(), other, String::from("p1"))
        ],
        "each page once, by its latest choice"
    );

    let mut later = browser_with(&["home"]);
    later.profiles[0].state = BrowserProfileStateV1::Ready;
    let file = later.clone();
    let mut rows = ProfileRows::default();
    let chose_a = rows.note_choice(page());
    assert!(rows.begin_store_allocation(&mut later, "p1", (window(), page(), chose_a), STORES));
    let _chose_b = rows.note_choice(page());
    let on_disk = later.clone();
    let moved = rig.turn(&mut later, &on_disk, false, &mut rows, &FREE);
    assert!(
        moved.allocated.is_empty(),
        "the page chose again: the write moves it nowhere"
    );
    let _ = file;

    let mut refused = browser_with(&["work"]);
    refused.profiles[0].state = BrowserProfileStateV1::Ready;
    let file = refused.clone();
    let mut rows = ProfileRows::default();
    for leaf in [page(), other] {
        let choice = rows.note_choice(leaf);
        rows.begin_store_allocation(&mut refused, "p1", (window(), leaf, choice), STORES);
    }
    let moved = rig.turn(&mut refused, &file, true, &mut rows, &FREE);
    assert!(moved.allocated.is_empty(), "a refused write moves no page");
    assert_eq!(refused.profiles[0].store, None);
    assert!(!rows.allocation_is_out("p1"));
}

/// **A named profile stands at the one generation it is composed under**, and at none once gone
/// (T-05-BROWSER-TOOLS, the rework's nit): what the door composes a call under and what its facts
/// answer are the same [`PROFILE_GENERATION`], so a grant given for a profile holds while it
/// stands.
#[test]
fn a_named_profile_stands_at_the_generation_its_calls_are_composed_under() {
    let mut browser = bt_persist::BrowserV1 {
        profiles: vec![bt_persist::BrowserProfileV1 {
            id: "p3".to_owned(),
            name: "school Canvas".to_owned(),
            made: 1_764_800_000,
            used: 0,
            ask_before_acting: false,
            social: false,
            state: bt_persist::BrowserProfileStateV1::Ready,
            store: None,
        }],
        ..bt_persist::BrowserV1::default()
    };
    let composed = named_profile_of(&browser, "p3").expect("it stands");
    assert_eq!(composed.generation, PROFILE_GENERATION);
    assert_eq!(
        profile_generation_now(&browser, "p3"),
        Some(composed.generation)
    );
    assert_eq!(profile_generation_now(&browser, "p4"), None);
    browser.profiles[0].state = bt_persist::BrowserProfileStateV1::Removing;
    assert_eq!(
        profile_generation_now(&browser, "p3"),
        None,
        "going is gone"
    );
}
