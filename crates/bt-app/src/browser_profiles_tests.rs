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
        add_profile(&mut browser, name, 1_764_800_000).expect("a fresh name is taken");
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
            environment_request(&PaneProfile::Named(id.to_owned()), &web_folder()).is_err(),
            "{id:?} was asked for"
        );
    }
    let request = environment_request(&PaneProfile::Named("p3".into()), &web_folder())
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
    let own = environment_request(&PaneProfile::Own, &web_folder()).expect("own");
    let blank = environment_request(&PaneProfile::Blank, &web_folder()).expect("blank");
    let named = environment_request(&PaneProfile::Named("p1".into()), &web_folder()).expect("p1");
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
    let request = environment_request(&PaneProfile::Blank, &web_folder()).expect("blank");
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
    let first = environment_request(&PaneProfile::Blank, &web_folder()).expect("blank");
    let second = environment_request(&PaneProfile::Blank, &web_folder()).expect("blank");
    assert_ne!(first.profile(), second.profile(), "one Blank per pane");
    assert_ne!(first.folder(), second.folder());

    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let named = environment_request(&PaneProfile::Named("p2".into()), &web_folder()).expect("p2");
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
        add_profile(&mut browser, "  school Canvas  ", 1),
        Ok("p1".to_owned())
    );
    assert_eq!(browser.profiles[0].name, "school Canvas");
    assert_eq!(
        add_profile(&mut browser, "SCHOOL canvas", 2),
        Err(AddProfileRefusal::Name(ProfileNameRefusal::Taken))
    );
    assert_eq!(
        add_profile(&mut browser, "   ", 2),
        Err(AddProfileRefusal::Name(ProfileNameRefusal::Missing))
    );
    assert_eq!(
        add_profile(&mut browser, "a\nb", 2),
        Err(AddProfileRefusal::Name(ProfileNameRefusal::Malformed))
    );
    assert_eq!(
        add_profile(&mut browser, &"x".repeat(65), 2),
        Err(AddProfileRefusal::Name(ProfileNameRefusal::Malformed))
    );
    assert_eq!(add_profile(&mut browser, "work", 3), Ok("p2".to_owned()));
    assert_eq!(rename_profile(&mut browser, "p1", "School CANVAS"), Ok(()));
    assert_eq!(browser.profiles[0].name, "School CANVAS");
    assert_eq!(
        rename_profile(&mut browser, "p1", "Work"),
        Err(ProfileNameRefusal::Taken)
    );
    let removed = delete_browser_profile(&mut browser, "p2", |_| Ok(())).expect("unused");
    assert_eq!(removed.name, "work");
    assert_eq!(
        add_profile(&mut browser, "work", 4),
        Ok("p3".to_owned()),
        "a deleted profile's number is never handed out again"
    );
    let full = &mut BrowserV1 {
        profiles: Vec::new(),
        minted: u64::MAX,
    };
    assert_eq!(
        add_profile(full, "late", 5),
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

/// RED (plant P1) — **a profile a pane uses, or whose browser still runs, is not deleted**: the
/// platform's answer is asked before the record goes, and its refusal leaves the record exactly as
/// it was — the folder is never removed under a running browser (BMI §4).
///
/// MUTATION (P1): `delete_browser_profile` takes the record without asking — the running
/// profile's record goes.
///
/// Run on macOS too: `cargo test -p bt-app --bin folio -- browser_profiles::tests::a_profile_in_use_or_running_is_not_deleted`.
#[test]
fn a_profile_in_use_or_running_is_not_deleted() {
    let mut browser = browser_with(&["school Canvas", "work"]);
    let before = browser.clone();
    let asked = std::cell::RefCell::new(Vec::new());
    for refusal in [
        RemovalRefusal::BrowserRunning,
        RemovalRefusal::InUse { panes: 2 },
    ] {
        let answer = delete_browser_profile(&mut browser, "p1", |profile| {
            asked.borrow_mut().push(profile.clone());
            Err(refusal.clone())
        });
        assert_eq!(answer, Err(BrowserDeleteRefusal::InUse(refusal)));
        assert_eq!(browser, before, "nothing changed");
    }
    assert_eq!(
        *asked.borrow(),
        vec![BrowserProfile::Named("p1".into()); 2],
        "the platform is asked about the profile by its id"
    );
    assert_eq!(
        delete_browser_profile(&mut browser, "p9", |_| Ok(())),
        Err(BrowserDeleteRefusal::Unknown)
    );
    let taken = delete_browser_profile(&mut browser, "p1", |_| Ok(())).expect("free");
    assert_eq!(taken.id, "p1");
    assert_eq!(browser.profiles.len(), 1);
}

/// **A deleted profile's folder is removed, and one that was never made is no error**: a profile
/// no pane opened on has no folder yet.
#[test]
fn a_deleted_profiles_folder_is_removed_and_a_missing_one_is_no_error() {
    let folder = std::env::temp_dir().join(format!(
        "bt-profile-folder-{}-{}",
        std::process::id(),
        mint_blank_id()
    ));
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
