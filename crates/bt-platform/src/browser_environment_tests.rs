//! The rules of one environment per browser profile, with stand-ins for the engine
//! (0.5.0 ticket 6, contract C4): the map, the refusals, the lifetimes, the panes,
//! the cap, the overrides, the policies, the cleanup record and the next start's
//! sweep. `E` is a `u32` here; on Windows it is `ICoreWebView2Environment`.

use super::*;
use crate::admission::WorkerCtx;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

/// An absolute folder no test touches on disk: the map reads no file.
fn base() -> PathBuf {
    std::env::temp_dir().join("bt-environments")
}

fn root() -> PathBuf {
    base().join("BrowserProfiles").join("Blank")
}

fn own() -> EnvironmentRequest {
    EnvironmentRequest::own(base().join("folio-web"))
}

fn blank(id: &str, endpoint: bool) -> EnvironmentRequest {
    EnvironmentRequest::blank(&root(), id, endpoint).expect("a plain id under an absolute root")
}

fn named(id: &str) -> EnvironmentRequest {
    EnvironmentRequest::named(id.to_owned(), base().join("named").join(id))
}

/// Who heard what, in order.
type Heard = Rc<RefCell<Vec<(&'static str, Option<String>)>>>;

fn listener(heard: &Heard, name: &'static str) -> EnvironmentAnswer {
    let heard = Rc::clone(heard);
    Box::new(move |error| heard.borrow_mut().push((name, error)))
}

fn created(asked: Result<MapAsk, EnvironmentRefusal>) -> EnvironmentTicket {
    match asked {
        Ok(MapAsk::Create(ticket)) => ticket,
        Ok(_) => panic!("a creation call was expected"),
        Err(refusal) => panic!("refused: {refusal}"),
    }
}

/// The caller's half of an arrival: everybody waiting hears it.
fn deliver(arrival: MapArrival) -> (Option<u64>, Option<EnvironmentTicket>) {
    for answer in arrival.waiting {
        answer(arrival.error.clone());
    }
    (arrival.lifetime, arrival.retry)
}

/// A map with `request`'s environment up, answering its lifetime.
fn live(map: &mut EnvironmentMap<u32>, request: &EnvironmentRequest, value: u32) -> u64 {
    let heard: Heard = Rc::default();
    let ticket = created(map.ask(request, listener(&heard, "page")));
    let (lifetime, _) = deliver(map.arrived(&ticket, Ok(value)));
    lifetime.expect("the environment came up")
}

// ── The map: one entry per profile ──────────────────────────────────────────

#[test]
fn asks_for_one_profile_join_one_call_and_two_profiles_make_two() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let heard: Heard = Rc::default();
    let first = created(map.ask(&own(), listener(&heard, "a")));
    assert!(matches!(
        map.ask(&own(), listener(&heard, "b")),
        Ok(MapAsk::Joined)
    ));
    let other = created(map.ask(&named("work"), listener(&heard, "c")));
    assert_ne!(
        first.entry, other.entry,
        "each profile is an entry of its own"
    );
    deliver(map.arrived(&first, Ok(1)));
    assert_eq!(*heard.borrow(), vec![("a", None), ("b", None)]);
    assert_eq!(
        map.environment(&BrowserProfile::Own).map(|(e, _)| e),
        Some(1)
    );
    assert!(
        map.environment(&BrowserProfile::Named("work".into()))
            .is_none(),
        "one profile's environment is not another's"
    );
    deliver(map.arrived(&other, Ok(2)));
    assert_eq!(heard.borrow().len(), 3);
    assert!(matches!(
        map.ask(&own(), listener(&heard, "d")),
        Ok(MapAsk::Answer(_))
    ));
}

/// RED (plant 1) — **a second profile reusing the first one's folder is refused.**
/// Two environments over one folder with different options is `0x8007139F`, and a
/// Blank folder is deleted with its pane: whichever profile came second would lose
/// its data or delete another's.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_second_profile_reusing_the_first_folder_is_refused`.
#[test]
fn a_second_profile_reusing_the_first_folder_is_refused() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let heard: Heard = Rc::default();
    created(map.ask(&own(), listener(&heard, "own")));
    let thief = EnvironmentRequest::named("thief".into(), base().join("folio-web"));
    assert_eq!(
        map.admit(&thief),
        Err(EnvironmentRefusal::FolderInUse {
            holder: BrowserProfile::Own
        })
    );
    // A Blank whose root is Folio's own folder would sit inside it.
    let blank_thief = EnvironmentRequest::blank(&base().join("folio-web"), "b", true)
        .expect("a plain id under an absolute root");
    assert!(matches!(
        map.ask(&blank_thief, listener(&heard, "blank")),
        Err(EnvironmentRefusal::FolderInUse { .. })
    ));
    assert_eq!(map.blank_count(), 0, "a refused ask leaves no entry behind");
}

/// RED (plant 8) — Codex review of the branch, item 4: **another spelling of a
/// folder in use is the same folder** — its case, a `..` through a sibling, a
/// trailing separator or dot, the verbatim prefix — and a folder inside or around
/// it is not one of its own either.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::another_spelling_of_a_folder_in_use_is_refused`.
#[test]
fn another_spelling_of_a_folder_in_use_is_refused() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let heard: Heard = Rc::default();
    created(map.ask(&own(), listener(&heard, "own")));
    let held = base().join("folio-web");
    let text = held.to_str().expect("a Unicode test path").to_owned();
    let mut spellings = vec![
        PathBuf::from(text.to_uppercase()),
        base().join("x").join("..").join("folio-web"),
        base().join(".").join("folio-web"),
        PathBuf::from(format!("{text}{}", std::path::MAIN_SEPARATOR)),
        held.join("inside"),
        base(),
    ];
    if cfg!(windows) {
        spellings.push(PathBuf::from(format!("{text}.")));
        spellings.push(PathBuf::from(format!(r"\\?\{text}")));
        spellings.push(PathBuf::from(text.replace('\\', "/")));
    }
    for spelling in spellings {
        let thief = EnvironmentRequest::named("thief".into(), spelling.clone());
        assert_eq!(
            map.admit(&thief),
            Err(EnvironmentRefusal::FolderInUse {
                holder: BrowserProfile::Own
            }),
            "{}",
            spelling.display()
        );
    }
    assert_eq!(
        map.admit(&EnvironmentRequest::named(
            "relative".into(),
            PathBuf::from("folio-web")
        ))
        .map_err(|refusal| matches!(refusal, EnvironmentRefusal::FolderUnnamed(_))),
        Err(true),
        "a folder that is not absolute is no folder of its own"
    );
    assert_eq!(map.admit(&named("beside")), Ok(()), "a sibling is its own");
}

/// Codex review of the branch, item 4: **a Blank profile is asked for by its root
/// and its id, never by a folder**: the id is one plain name, and its folder and
/// record are always `<root>\<id>` and `<root>\<id>.record`.
#[test]
fn a_blank_is_named_by_its_root_and_a_plain_id() {
    let request = blank("b1", true);
    assert_eq!(request.folder(), root().join("b1"));
    assert_eq!(
        request.record(),
        Some(blank_record_path(&root(), "b1").as_path())
    );
    for id in [
        "",
        "..",
        ".",
        "a/b",
        "a\\b",
        "c:",
        "a b",
        "x".repeat(65).as_str(),
    ] {
        assert!(
            EnvironmentRequest::blank(&root(), id, true).is_err(),
            "{id:?} names a Blank"
        );
    }
    assert!(EnvironmentRequest::blank(Path::new("relative"), "b", true).is_err());
    assert!(is_blank_id("agent-7_b"));
}

#[test]
fn the_same_profile_asked_with_other_options_is_refused() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let heard: Heard = Rc::default();
    created(map.ask(&blank("b1", true), listener(&heard, "a")));
    assert_eq!(
        map.admit(&blank("b1", false)),
        Err(EnvironmentRefusal::OptionsDiffer(BrowserProfile::Blank(
            "b1".into()
        )))
    );
    assert_eq!(
        map.admit(&blank("b1", true)),
        Ok(()),
        "the same request joins"
    );
}

#[test]
fn only_a_request_with_an_endpoint_carries_the_browser_argument() {
    assert_eq!(own().browser_arguments(), None);
    assert_eq!(named("work").browser_arguments(), None);
    assert_eq!(blank("b", false).browser_arguments(), None);
    assert_eq!(
        blank("b", true).browser_arguments(),
        Some(ENDPOINT_BROWSER_ARGUMENT)
    );
    assert_eq!(ENDPOINT_BROWSER_ARGUMENT, "--remote-debugging-port=0");
    assert!(own().record().is_none() && named("n").record().is_none());
    assert_eq!(
        blank("b", true).record(),
        Some(blank_record_path(&root(), "b").as_path())
    );
}

// ── Lifetimes ───────────────────────────────────────────────────────────────

/// Codex finding 1: **an entry erased and inserted again restarts its slot's
/// tickets**, so a late completion of the first entry carries a ticket the second
/// also uses — and must not be adopted by it.
#[test]
fn a_late_completion_of_an_erased_entry_is_not_adopted_by_its_successor() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let heard: Heard = Rc::default();
    let earlier = created(map.ask(&named("n"), listener(&heard, "earlier")));
    assert!(map.erase(&BrowserProfile::Named("n".into()), earlier.entry));
    let later = created(map.ask(&named("n"), listener(&heard, "later")));
    assert_eq!(earlier.ticket, later.ticket, "the slot's tickets restarted");
    assert_ne!(earlier.entry, later.entry);
    let (lifetime, retry) = deliver(map.arrived(&earlier, Ok(7)));
    assert_eq!((lifetime, retry), (None, None));
    assert!(
        heard.borrow().is_empty(),
        "nobody heard the erased entry's call"
    );
    assert!(
        map.environment(&BrowserProfile::Named("n".into()))
            .is_none()
    );
    deliver(map.arrived(&later, Ok(8)));
    assert_eq!(*heard.borrow(), vec![("later", None)]);
    assert_eq!(
        map.environment(&BrowserProfile::Named("n".into()))
            .map(|(e, _)| e),
        Some(8)
    );
}

/// The slot's rule, per key: **a request forgotten while its call is outstanding
/// makes no second call beside it**; the asks after it wait, and one creation is
/// made for all of them once the first call completes.
#[test]
fn a_forgotten_request_waits_for_its_call_before_the_next_one_is_made() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let heard: Heard = Rc::default();
    let first = created(map.ask(&own(), listener(&heard, "first")));
    assert!(map.forget_request(&BrowserProfile::Own));
    assert!(matches!(
        map.ask(&own(), listener(&heard, "second")),
        Ok(MapAsk::AfterOutstanding)
    ));
    let (lifetime, retry) = deliver(map.arrived(&first, Ok(1)));
    assert_eq!(lifetime, None, "the forgotten call is not adopted");
    let retry = retry.expect("one creation is owed to both asks");
    assert_eq!(retry.entry, first.entry);
    deliver(map.arrived(&retry, Ok(2)));
    assert_eq!(*heard.borrow(), vec![("first", None), ("second", None)]);
    assert!(
        !map.forget_request(&BrowserProfile::Own),
        "nothing in flight"
    );
}

/// Codex finding 2: **a crash reported by every pane on an environment invalidates
/// it once** — the second report finds the lifetime already replaced and does not
/// throw away the environment the first report's rebuild made.
#[test]
fn a_crash_reported_by_several_panes_invalidates_its_environment_once() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let lifetime = live(&mut map, &own(), 1);
    assert!(map.attach_pane(&BrowserProfile::Own, lifetime));
    assert!(map.attach_pane(&BrowserProfile::Own, lifetime));
    assert_eq!(
        map.invalidate(&BrowserProfile::Own, lifetime),
        Invalidated::Forgotten
    );
    let rebuilt = live(&mut map, &own(), 2);
    assert_ne!(rebuilt, lifetime);
    assert_eq!(
        map.invalidate(&BrowserProfile::Own, lifetime),
        Invalidated::Already,
        "the second pane's report is for a lifetime that is gone"
    );
    assert_eq!(
        map.environment(&BrowserProfile::Own),
        Some((2, rebuilt)),
        "the rebuilt environment stands"
    );
}

#[test]
fn a_crashed_blank_environment_closes_rather_than_being_made_again() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Blank("b".into());
    let lifetime = live(&mut map, &blank("b", true), 1);
    assert_eq!(map.invalidate(&profile, lifetime), Invalidated::Closing);
    assert_eq!(map.life(&profile), Some(EnvironmentLife::Closing));
    let heard: Heard = Rc::default();
    assert!(matches!(
        map.ask(&blank("b", true), listener(&heard, "again")),
        Err(EnvironmentRefusal::Closing(_))
    ));
}

/// RED (plant 11) — Codex review of the branch, item 7: **a runtime update
/// invalidates every environment made before it was taken up, each once** —
/// whichever was made first and whichever reports it: a Blank made after the
/// reporter still runs the old runtime. An environment made after the update is
/// left alone, and the same update reported again by a pane whose environment it
/// already replaced does nothing.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_runtime_update_invalidates_every_environment_made_before_it_once`.
#[test]
fn a_runtime_update_invalidates_every_environment_made_before_it_once() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let own_lifetime = live(&mut map, &own(), 1);
    let named_lifetime = live(&mut map, &named("n"), 2);
    let blank_lifetime = live(&mut map, &blank("b", false), 3);
    assert!(own_lifetime < named_lifetime && named_lifetime < blank_lifetime);
    let invalidated = map.invalidate_for_update(&BrowserProfile::Named("n".into()), named_lifetime);
    assert_eq!(
        invalidated,
        vec![
            (BrowserProfile::Own, Invalidated::Forgotten),
            (BrowserProfile::Blank("b".into()), Invalidated::Closing),
            (BrowserProfile::Named("n".into()), Invalidated::Forgotten),
        ],
        "the Blank made after the reporter is on the old runtime too"
    );
    let rebuilt = live(&mut map, &own(), 4);
    assert!(
        map.invalidate_for_update(&BrowserProfile::Own, own_lifetime)
            .is_empty(),
        "a second report of the same update, from a lifetime it replaced, does nothing"
    );
    assert_eq!(map.environment(&BrowserProfile::Own), Some((4, rebuilt)));
    // A later update, reported from the environment made after the first.
    assert_eq!(
        map.invalidate_for_update(&BrowserProfile::Own, rebuilt),
        vec![(BrowserProfile::Own, Invalidated::Forgotten)]
    );
}

/// The spare compares the epoch it was made under (0.4.5 ticket 60): **a
/// profile's epoch never comes back to a value it had**, through an entry made
/// again after one was erased, or after everything was let go of.
#[test]
fn a_profiles_epoch_never_comes_back_to_a_value_it_had() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let mut seen = vec![map.epoch(&BrowserProfile::Own)];
    let mut saw = |map: &EnvironmentMap<u32>| {
        let epoch = map.epoch(&BrowserProfile::Own);
        assert!(!seen.contains(&epoch), "{epoch} came back");
        seen.push(epoch);
    };
    let lifetime = live(&mut map, &own(), 1);
    saw(&map);
    map.invalidate(&BrowserProfile::Own, lifetime);
    saw(&map);
    live(&mut map, &own(), 2);
    saw(&map);
    let entry = map.entry_id(&BrowserProfile::Own).expect("an entry");
    assert!(map.erase(&BrowserProfile::Own, entry));
    saw(&map);
    live(&mut map, &own(), 3);
    saw(&map);
    map.release_all();
    saw(&map);
    map.release_all();
    saw(&map);
}

// ── Panes ───────────────────────────────────────────────────────────────────

#[test]
fn the_last_pane_on_a_blank_environment_starts_its_close_and_a_kept_one_stays() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Blank("b".into());
    let lifetime = live(&mut map, &blank("b", true), 1);
    let entry = map.entry_id(&profile).expect("an entry");
    assert!(map.attach_pane(&profile, lifetime));
    assert!(map.attach_pane(&profile, lifetime));
    assert!(
        !map.attach_pane(&profile, lifetime + 100),
        "not this lifetime"
    );
    assert_eq!(map.detach_pane(&profile, entry), PaneLeft::Others(1));
    assert_eq!(map.detach_pane(&profile, entry), PaneLeft::LastOfBlank);
    assert_eq!(map.life(&profile), Some(EnvironmentLife::Closing));
    assert_eq!(map.detach_pane(&profile, entry + 100), PaneLeft::Stale);

    let own_lifetime = live(&mut map, &own(), 2);
    let own_entry = map.entry_id(&BrowserProfile::Own).expect("an entry");
    assert!(map.attach_pane(&BrowserProfile::Own, own_lifetime));
    assert_eq!(
        map.detach_pane(&BrowserProfile::Own, own_entry),
        PaneLeft::LastOfKept
    );
    assert_eq!(map.life(&BrowserProfile::Own), Some(EnvironmentLife::Live));
}

/// Codex review of the branch, item 6: **a Blank closed before any controller is
/// asked for has no browser to wait for**; one with a controller still asked for
/// waits for its answer, and one whose controller was made waits for its browser's
/// exit.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_blank_that_never_got_a_controller_has_nothing_to_wait_for`.
#[test]
fn a_blank_that_never_got_a_controller_has_nothing_to_wait_for() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Blank("b".into());
    live(&mut map, &blank("b", true), 1);
    let entry = map.entry_id(&profile).expect("an entry");
    assert!(map.close(&profile, entry));
    assert!(
        !map.awaits_a_browser(&profile, entry),
        "no controller was asked for: no browser can start"
    );

    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    live(&mut map, &blank("b", true), 1);
    map.controller_asked(&profile, entry_of(&map, &profile));
    let entry = entry_of(&map, &profile);
    assert!(map.close(&profile, entry));
    assert!(map.awaits_a_browser(&profile, entry), "its answer is owed");
    assert!(
        map.controller_answered(&profile, entry, None),
        "a refused controller was the last chance: nothing to wait for now"
    );

    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let lifetime = live(&mut map, &blank("b", true), 1);
    let entry = entry_of(&map, &profile);
    map.controller_asked(&profile, entry);
    assert!(
        !map.controller_answered(&profile, entry, Some(lifetime)),
        "not closing"
    );
    assert!(map.close(&profile, entry));
    assert!(
        map.awaits_a_browser(&profile, entry),
        "a browser started: its exit is what the close waits for"
    );
}

fn entry_of(map: &EnvironmentMap<u32>, profile: &BrowserProfile) -> u64 {
    map.entry_id(profile).expect("an entry")
}

#[test]
fn a_lost_connection_closes_a_live_blank_environment_once() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Blank("b".into());
    live(&mut map, &blank("b", true), 1);
    let entry = map.entry_id(&profile).expect("an entry");
    assert!(map.close(&profile, entry));
    assert!(!map.close(&profile, entry), "already closing");
    assert!(!map.close(&profile, entry + 1), "another entry's close");
    map.exited(&profile, entry, None);
    assert_eq!(map.life(&profile), Some(EnvironmentLife::Exited));
    assert!(map.environment(&profile).is_none(), "let go of once exited");
}

#[test]
fn a_blank_closed_before_its_environment_arrived_is_let_go_of() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Blank("b".into());
    let heard: Heard = Rc::default();
    let ticket = created(map.ask(&blank("b", true), listener(&heard, "page")));
    assert!(map.close(&profile, ticket.entry));
    let (lifetime, _) = deliver(map.arrived(&ticket, Ok(1)));
    assert_eq!(lifetime, None);
    assert_eq!(map.life(&profile), Some(EnvironmentLife::Exited));
    assert!(map.environment(&profile).is_none());
    assert!(
        heard.borrow()[0].1.is_some(),
        "the asker hears that it closed, not that it came up"
    );
}

#[test]
fn a_failed_blank_creation_owes_only_its_cleanup() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Blank("b".into());
    let heard: Heard = Rc::default();
    let ticket = created(map.ask(&blank("b", true), listener(&heard, "page")));
    deliver(map.arrived(&ticket, Err("refused".into())));
    assert_eq!(*heard.borrow(), vec![("page", Some("refused".to_owned()))]);
    assert_eq!(map.life(&profile), Some(EnvironmentLife::Exited));
    assert_eq!(map.blank_count(), 1, "its place is held until it is erased");
    assert!(map.erase(&profile, ticket.entry));
    assert_eq!(map.blank_count(), 0);
}

// ── The cap ─────────────────────────────────────────────────────────────────

/// RED (plant 4) — **the cap refuses the new one and closes nobody else.** Every
/// Blank environment counts — being created, live, closing, exited and not yet
/// cleaned — and the fifth ask is refused with the remedy, while the four that
/// exist keep their panes and their lives.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::the_cap_refuses_the_new_blank_and_closes_nobody_else`.
#[test]
fn the_cap_refuses_the_new_blank_and_closes_nobody_else() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    assert_eq!(BLANK_ENVIRONMENT_CAP, 4, "the owner's packet Q5");
    let heard: Heard = Rc::default();
    // One being created, one live with a pane, one closing, one exited not cleaned.
    created(map.ask(&blank("creating", true), listener(&heard, "c")));
    let live_lifetime = live(&mut map, &blank("live", true), 1);
    let live_profile = BrowserProfile::Blank("live".into());
    assert!(map.attach_pane(&live_profile, live_lifetime));
    let closing_lifetime = live(&mut map, &blank("closing", true), 2);
    let closing = BrowserProfile::Blank("closing".into());
    assert!(map.attach_pane(&closing, closing_lifetime));
    let closing_entry = map.entry_id(&closing).expect("an entry");
    assert_eq!(
        map.detach_pane(&closing, closing_entry),
        PaneLeft::LastOfBlank
    );
    live(&mut map, &blank("exited", false), 3);
    let exited = BrowserProfile::Blank("exited".into());
    map.exited(&exited, map.entry_id(&exited).expect("an entry"), None);
    assert_eq!(map.blank_count(), 4);

    let before: Vec<_> = ["creating", "live", "closing", "exited"]
        .iter()
        .map(|id| {
            let profile = BrowserProfile::Blank((*id).into());
            (map.life(&profile), map.panes(&profile))
        })
        .collect();
    let refused = map.ask(&blank("fifth", true), listener(&heard, "fifth"));
    let Err(refusal) = refused else {
        panic!("the fifth Blank environment was admitted");
    };
    assert_eq!(
        refusal,
        EnvironmentRefusal::CapReached { count: 4, limit: 4 }
    );
    assert!(
        refusal.to_string().contains("close one of your own"),
        "the refusal says the remedy: {refusal}"
    );
    let after: Vec<_> = ["creating", "live", "closing", "exited"]
        .iter()
        .map(|id| {
            let profile = BrowserProfile::Blank((*id).into());
            (map.life(&profile), map.panes(&profile))
        })
        .collect();
    assert_eq!(before, after, "nobody else's pane was closed for it");
    assert!(map.life(&BrowserProfile::Blank("fifth".into())).is_none());
    // Folio's own and a named profile are not Blank and do not count.
    created(map.ask(&own(), listener(&heard, "own")));
    created(map.ask(&named("n"), listener(&heard, "named")));
    // A place is free only once an entry is erased, not when its close starts.
    assert!(map.erase(&exited, map.entry_id(&exited).expect("an entry")));
    created(map.ask(&blank("fifth", true), listener(&heard, "fifth")));
}

// ── Removal ─────────────────────────────────────────────────────────────────

/// Codex review of the branch, item 7: **a named profile may be removed once no
/// pane uses it and its browser has exited** — the browser's run told by the
/// controllers made on it and the owner's own exit watch — and its environment
/// stays for the next page; Folio's own never.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_profile_is_never_removed_while_in_use_or_running`.
#[test]
fn a_profile_is_never_removed_while_in_use_or_running() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    assert_eq!(
        map.may_remove(&BrowserProfile::Own),
        Err(RemovalRefusal::FolioOwn)
    );
    let profile = BrowserProfile::Named("n".into());
    assert_eq!(map.may_remove(&profile), Ok(()), "not open at all");
    let lifetime = live(&mut map, &named("n"), 1);
    assert_eq!(
        map.may_remove(&profile),
        Ok(()),
        "an environment alone starts no browser (S-1)"
    );
    assert!(map.attach_pane(&profile, lifetime));
    let entry = map.entry_id(&profile).expect("an entry");
    map.controller_asked(&profile, entry);
    map.controller_answered(&profile, entry, Some(lifetime));
    assert_eq!(
        map.may_remove(&profile),
        Err(RemovalRefusal::InUse { panes: 1 })
    );
    map.detach_pane(&profile, entry);
    assert_eq!(
        map.may_remove(&profile),
        Err(RemovalRefusal::BrowserRunning),
        "the last pane gone, its browser still runs"
    );
    map.exited(&profile, entry, Some(lifetime));
    assert_eq!(map.may_remove(&profile), Ok(()));
    assert_eq!(
        map.life(&profile),
        Some(EnvironmentLife::Live),
        "a named profile's environment stays for the next page"
    );
    assert_eq!(map.environment(&profile), Some((1, lifetime)));
}

/// RED (Codex review of T-05-BROWSER-PROFILES, P1) — **a named profile's environment
/// is retired for its removal only when it may be removed, and then in the same
/// step**: refused, and nothing changed, while a pane uses it or its browser runs;
/// once it may go, its entry is erased and its id answered, so the folder has no
/// environment over it and a later ask makes a new entry. A profile never opened
/// has nothing to retire.
///
/// MUTATION: erase without asking `may_remove` — the entry of a profile a pane uses
/// is let go of under the pane.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_named_profiles_environment_is_retired_only_when_it_may_be_removed`.
#[test]
fn a_named_profiles_environment_is_retired_only_when_it_may_be_removed() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Named("n".into());
    assert_eq!(map.retire_for_removal(&profile), Ok(None), "never opened");
    let lifetime = live(&mut map, &named("n"), 1);
    assert!(map.attach_pane(&profile, lifetime));
    let entry = map.entry_id(&profile).expect("an entry");
    map.controller_asked(&profile, entry);
    map.controller_answered(&profile, entry, Some(lifetime));
    assert_eq!(
        map.retire_for_removal(&profile),
        Err(RemovalRefusal::InUse { panes: 1 })
    );
    assert_eq!(map.entry_id(&profile), Some(entry), "nothing changed");
    map.detach_pane(&profile, entry);
    assert_eq!(
        map.retire_for_removal(&profile),
        Err(RemovalRefusal::BrowserRunning)
    );
    assert_eq!(map.entry_id(&profile), Some(entry), "nothing changed");
    map.exited(&profile, entry, Some(lifetime));
    assert_eq!(map.retire_for_removal(&profile), Ok(Some(entry)));
    assert_eq!(map.entry_id(&profile), None, "the entry is gone");
    assert_eq!(map.environment(&profile), None, "and its environment");
    let again = live(&mut map, &named("n"), 2);
    assert_ne!(
        map.entry_id(&profile),
        Some(entry),
        "a later ask is a new entry ({again})"
    );
    assert_eq!(
        map.retire_for_removal(&BrowserProfile::Own),
        Err(RemovalRefusal::FolioOwn)
    );
}

/// RED (plant 15) — Codex second review of the branch, item 6: **a Blank whose
/// environment arrived and which a runtime update let go of before any controller
/// was asked for has nothing to wait for when it closes.** No controller can answer
/// and no browser can exit on it, so the close settles it on the spot — told by the
/// adoption, not by an environment still being cached. One whose controller was
/// made still waits for its browser's exit, and one never adopted is its arrival's
/// to settle.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_blank_an_update_let_go_of_before_any_controller_has_nothing_to_wait_for`.
#[test]
fn a_blank_an_update_let_go_of_before_any_controller_has_nothing_to_wait_for() {
    let profile = BrowserProfile::Blank("b".into());
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let lifetime = live(&mut map, &blank("b", true), 1);
    let entry = entry_of(&map, &profile);
    assert_eq!(
        map.invalidate_for_update(&profile, lifetime),
        vec![(profile.clone(), Invalidated::Closing)]
    );
    assert!(
        map.environment(&profile).is_none(),
        "the update let go of it"
    );
    map.close(&profile, entry);
    assert!(
        map.settled_without_a_browser(&profile, entry),
        "an update then a close: nothing can ever finish it but this"
    );

    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let lifetime = live(&mut map, &blank("b", true), 1);
    let entry = entry_of(&map, &profile);
    map.controller_asked(&profile, entry);
    map.controller_answered(&profile, entry, Some(lifetime));
    map.invalidate_for_update(&profile, lifetime);
    map.close(&profile, entry);
    assert!(
        !map.settled_without_a_browser(&profile, entry),
        "a browser started: its exit is what the close waits for"
    );

    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let heard: Heard = Rc::default();
    let ticket = created(map.ask(&blank("b", true), listener(&heard, "page")));
    assert!(map.close(&profile, ticket.entry));
    assert!(
        !map.settled_without_a_browser(&profile, ticket.entry),
        "its creation is in flight: the arrival settles it"
    );
}

/// RED (plant 16) — Codex second review of the branch, item 7: **a named profile
/// with a controller still asked for is not removed** — that controller may yet
/// start its browser — though no pane is on it and no browser has run.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_controller_still_asked_for_keeps_a_named_profile`.
#[test]
fn a_controller_still_asked_for_keeps_a_named_profile() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Named("n".into());
    live(&mut map, &named("n"), 1);
    let entry = entry_of(&map, &profile);
    map.controller_asked(&profile, entry);
    assert_eq!(
        map.may_remove(&profile),
        Err(RemovalRefusal::BrowserRunning),
        "its host closed before the controller answered: a browser may still start"
    );
    map.controller_answered(&profile, entry, None);
    assert_eq!(
        map.may_remove(&profile),
        Ok(()),
        "refused: no browser started"
    );
}

/// Codex second review of the branch, item 7: **a named profile invalidated while
/// its browser runs is running until that browser's own exit** — and that exit
/// never clears the browser a later environment of the same profile started.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::an_invalidated_named_profile_runs_until_that_browsers_own_exit`.
#[test]
fn an_invalidated_named_profile_runs_until_that_browsers_own_exit() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Named("n".into());
    let first = live(&mut map, &named("n"), 1);
    let entry = entry_of(&map, &profile);
    map.controller_asked(&profile, entry);
    map.controller_answered(&profile, entry, Some(first));
    assert_eq!(map.invalidate(&profile, first), Invalidated::Forgotten);
    assert_eq!(
        map.may_remove(&profile),
        Err(RemovalRefusal::BrowserRunning),
        "invalidated, its browser still runs"
    );
    assert!(map.may_have_a_browser(&profile, entry, first));
    let second = live(&mut map, &named("n"), 2);
    assert_eq!(
        entry_of(&map, &profile),
        entry,
        "the same entry, made again"
    );
    map.controller_asked(&profile, entry);
    map.controller_answered(&profile, entry, Some(second));
    map.exited(&profile, entry, Some(first));
    assert!(!map.may_have_a_browser(&profile, entry, first));
    assert_eq!(
        map.may_remove(&profile),
        Err(RemovalRefusal::BrowserRunning),
        "the first browser's exit is not the second's"
    );
    map.exited(&profile, entry, Some(second));
    assert_eq!(map.may_remove(&profile), Ok(()));
}

/// RED (plant 17) — Codex second review of the branch, item 7: **the owner's watch
/// on an invalidated environment retires and stays until that environment's
/// browser exits** — taken off at the invalidation, that exit would never be heard
/// and the profile never removable. Its exit, once heard, takes it off and is told
/// to its own lifetime; the current watch stays after an exit (the environment may
/// start a browser again); a retiring watch on which no browser can run is taken
/// off at once.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_retired_watch_stays_until_its_browsers_exit`.
#[test]
fn a_retired_watch_stays_until_its_browsers_exit() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let mut watches = ExitWatches::<&'static str>::new();
    let profile = BrowserProfile::Named("n".into());
    let first = live(&mut map, &named("n"), 1);
    let entry = entry_of(&map, &profile);
    let first_watch = watches.mint();
    watches.adopt(first_watch, &profile, entry, first, "first");
    map.controller_asked(&profile, entry);
    map.controller_answered(&profile, entry, Some(first));

    assert_eq!(map.invalidate(&profile, first), Invalidated::Forgotten);
    watches.retire(&profile, entry);
    let gone =
        watches.settle(|profile, entry, lifetime| map.may_have_a_browser(profile, entry, lifetime));
    assert!(gone.is_empty(), "its browser still runs: the watch stays");

    let second = live(&mut map, &named("n"), 2);
    let second_watch = watches.mint();
    watches.adopt(second_watch, &profile, entry, second, "second");
    let (heard_profile, heard_entry, lifetime, done) = watches
        .heard(first_watch)
        .expect("the retired watch is still on");
    assert_eq!(
        (&heard_profile, heard_entry, lifetime, done),
        (&profile, entry, first, Some("first"))
    );
    map.exited(&heard_profile, heard_entry, Some(lifetime));
    assert_eq!(map.may_remove(&profile), Ok(()), "no browser runs any more");
    assert!(watches.heard(first_watch).is_none(), "taken off once heard");

    map.controller_asked(&profile, entry);
    map.controller_answered(&profile, entry, Some(second));
    let (_, _, lifetime, done) = watches.heard(second_watch).expect("the current watch");
    assert_eq!((lifetime, done), (second, None), "the current watch stays");
    map.exited(&profile, entry, Some(lifetime));
    assert!(watches.heard(second_watch).is_some());

    assert_eq!(map.invalidate(&profile, second), Invalidated::Forgotten);
    watches.retire(&profile, entry);
    let gone =
        watches.settle(|profile, entry, lifetime| map.may_have_a_browser(profile, entry, lifetime));
    assert_eq!(
        gone,
        vec!["second"],
        "no browser can run on it: taken off now"
    );
    assert!(watches.take_all().is_empty());
}

/// Ticket 6b — **the panes on an environment are listeners of its watch**: they
/// join the watch of the lifetime they are on (never a later one's), leave it
/// without taking the watch off, a retiring watch keeps telling the panes still on
/// its environment, and a watch taken off takes its listeners with it.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::the_panes_on_an_environment_listen_to_its_watch`.
#[test]
fn the_panes_on_an_environment_listen_to_its_watch() {
    let mut watches = ExitWatches::<&'static str, &'static str>::new();
    let profile = BrowserProfile::Named("n".into());
    let first = watches.mint();
    watches.adopt(first, &profile, 1, 7, "first");
    assert_eq!(watches.add_pane_listener(&profile, 1, 7, "a"), Some(first));
    assert_eq!(watches.add_pane_listener(&profile, 1, 7, "b"), Some(first));
    assert_eq!(
        watches.add_pane_listener(&profile, 1, 8, "c"),
        None,
        "no watch is held on lifetime 8"
    );
    assert_eq!(
        watches.add_pane_listener(&BrowserProfile::Own, 1, 7, "c"),
        None,
        "nor on another profile's environment"
    );

    watches.drop_pane_listener(first, |listener| *listener == "a");
    assert_eq!(watches.pane_listeners(first), vec!["b"], "a left; b stays");

    let second = watches.mint();
    watches.adopt(second, &profile, 1, 8, "second");
    assert_eq!(watches.add_pane_listener(&profile, 1, 8, "c"), Some(second));
    assert_eq!(
        watches.pane_listeners(first),
        vec!["b"],
        "the retiring watch still tells the pane on its environment"
    );
    assert_eq!(watches.pane_listeners(second), vec!["c"]);

    let (_, _, _, done) = watches.heard(first).expect("the retiring watch");
    assert_eq!(done, Some("first"), "its exit heard, it is taken off");
    assert!(
        watches.pane_listeners(first).is_empty(),
        "and its listeners with it"
    );
    assert_eq!(watches.take_entry(&profile, 1), vec!["second"]);
    assert!(watches.pane_listeners(second).is_empty());
}

// ── Overrides from outside Folio ────────────────────────────────────────────

#[test]
fn every_override_variable_of_the_table_is_named_once() {
    let names: BTreeSet<_> = WEBVIEW2_OVERRIDE_VARIABLES.iter().collect();
    assert_eq!(names.len(), WEBVIEW2_OVERRIDE_VARIABLES.len());
    for name in [
        "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
        "WEBVIEW2_USER_DATA_FOLDER",
        "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
        "WEBVIEW2_RELEASE_CHANNELS",
        "WEBVIEW2_CHANNEL_SEARCH_KIND",
        "WEBVIEW2_WAIT_FOR_SCRIPT_DEBUGGER",
        "WEBVIEW2_PIPE_FOR_SCRIPT_DEBUGGER",
    ] {
        assert!(names.contains(&name), "{name} is not removed at the entry");
    }
}

#[test]
fn clearing_the_overrides_is_what_every_creation_waits_for() {
    clear_webview2_overrides();
    assert!(webview2_overrides_cleared());
    for name in WEBVIEW2_OVERRIDE_VARIABLES {
        assert!(std::env::var_os(name).is_none(), "{name} is still set");
    }
}

/// RED (brief plant: keep an override variable) — **the clearing removes every
/// override variable** of the table, each once: watched through the list walk the
/// clearing applies to the process environment, which a test does not write.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::the_clearing_removes_every_override_variable`.
#[test]
fn the_clearing_removes_every_override_variable() {
    let mut set: BTreeSet<&str> = WEBVIEW2_OVERRIDE_VARIABLES.into_iter().collect();
    let mut removed = 0;
    remove_overrides(&mut |name| {
        assert!(set.remove(name), "{name} removed twice or not in the table");
        removed += 1;
    });
    assert!(set.is_empty(), "kept: {set:?}");
    assert_eq!(removed, WEBVIEW2_OVERRIDE_VARIABLES.len());
}

// ── Policies ────────────────────────────────────────────────────────────────

fn finding(policy: WebPolicy) -> PolicyFinding {
    PolicyFinding {
        policy,
        root: PolicyRoot::Machine,
        value_name: "*".into(),
    }
}

#[test]
fn added_arguments_refuse_only_an_agents_blank_and_a_moved_folder_every_profile_but_folios() {
    let arguments = PolicyFindings(vec![finding(WebPolicy::AdditionalBrowserArguments)]);
    assert!(matches!(
        arguments.refusal_for(&blank("b", true)),
        Some(PolicyRefusal::ArgumentsAdded(_))
    ));
    assert_eq!(arguments.refusal_for(&blank("b", false)), None);
    assert_eq!(arguments.refusal_for(&own()), None);
    assert_eq!(arguments.refusal_for(&named("n")), None);

    let moved = PolicyFindings(vec![PolicyFinding {
        policy: WebPolicy::UserDataFolder,
        root: PolicyRoot::User,
        value_name: "folio.exe".into(),
    }]);
    assert_eq!(moved.refusal_for(&own()), None, "Folio's own still opens");
    assert!(matches!(
        moved.refusal_for(&named("n")),
        Some(PolicyRefusal::FolderMoved(_))
    ));
    assert!(matches!(
        moved.refusal_for(&blank("b", false)),
        Some(PolicyRefusal::FolderMoved(_))
    ));

    let runtime = PolicyFindings(vec![
        finding(WebPolicy::BrowserExecutableFolder),
        finding(WebPolicy::ReleaseChannels),
        finding(WebPolicy::ChannelSearchKind),
    ]);
    assert_eq!(
        runtime.refusal_for(&blank("b", true)),
        None,
        "reported, not refused"
    );
    assert_eq!(runtime.reported().len(), 3);
}

/// **An agent's Blank is refused before its pane exists** (0.5.0 ticket 20): at the cap, under a
/// policy that adds arguments, and on a runtime below the floor or none — each with its sentence,
/// the cap's naming its count, its limit and the remedy.
#[test]
fn an_agents_blank_is_admitted_under_the_cap_the_policies_and_the_floor() {
    let none = PolicyFindings::default();
    let floor = || Ok("158.0.4370.45".to_owned());
    let agent = blank("agent-1", true);
    assert_eq!(agent_blank_admission(3, &none, floor(), &agent), Ok(()));
    let capped = agent_blank_admission(BLANK_ENVIRONMENT_CAP, &none, floor(), &agent);
    assert_eq!(capped, Err(AgentBlankRefusal::Cap(BLANK_ENVIRONMENT_CAP)));
    assert_eq!(
        capped.expect_err("refused").to_string(),
        "4 of 4 Blank browsers are open; close one of your browser panes."
    );
    let arguments = PolicyFindings(vec![finding(WebPolicy::AdditionalBrowserArguments)]);
    assert!(matches!(
        agent_blank_admission(0, &arguments, floor(), &agent),
        Err(AgentBlankRefusal::Policy(PolicyRefusal::ArgumentsAdded(_)))
    ));
    let old = agent_blank_admission(0, &none, Ok("157.0.1.2".to_owned()), &agent);
    assert_eq!(
        old,
        Err(AgentBlankRefusal::RuntimeTooOld("157.0.1.2".to_owned()))
    );
    assert!(
        old.expect_err("refused")
            .to_string()
            .contains("older than 158.0.4370.45")
    );
    assert!(matches!(
        agent_blank_admission(0, &none, Err("0x80070002".to_owned()), &agent),
        Err(AgentBlankRefusal::RuntimeTooOld(read)) if read.contains("0x80070002")
    ));
}

#[test]
fn a_policy_is_looked_up_under_the_programs_names_and_star_where_it_applies() {
    assert_eq!(
        policy_value_names(
            WebPolicy::AdditionalBrowserArguments,
            Some("Folio.Terminal"),
            Some("folio.exe")
        ),
        vec!["Folio.Terminal", "folio.exe", "*"]
    );
    assert_eq!(
        policy_value_names(WebPolicy::UserDataFolder, None, Some("folio.exe")),
        vec!["folio.exe"],
        "`*` cannot be used for the userDataFolder option"
    );
    assert_eq!(
        WebPolicy::ReleaseChannels.key(),
        format!(
            "Software{0}Policies{0}Microsoft{0}Edge{0}WebView2{0}ReleaseChannels",
            '\\'
        )
    );
}

#[test]
fn an_effective_folder_other_than_the_one_passed_is_refused() {
    let passed = PathBuf::from("C:/Users/x/AppData/Local/Folio/BrowserProfiles/Blank/b");
    assert_eq!(
        effective_folder_refusal(
            &passed,
            Path::new("c:/users/X/AppData/Local/Folio/BrowserProfiles/Blank/b/")
        ),
        None,
        "the same folder, named as Windows names it"
    );
    assert!(matches!(
        effective_folder_refusal(&passed, Path::new("D:/elsewhere")),
        Some(PolicyRefusal::EffectiveFolderDiffers { .. })
    ));
}

// ── The browser's identity ──────────────────────────────────────────────────

#[test]
fn only_the_runtimes_browser_started_after_the_ask_is_the_browser() {
    let browser = Path::new("C:/Program Files/WebView2/msedgewebview2.exe");
    assert!(is_the_browser(browser, 200, 100));
    assert!(is_the_browser(Path::new("MSEdgeWebView2.EXE"), 100, 100));
    assert!(
        !is_the_browser(browser, 99, 100),
        "a process created before Folio asked is a reused number"
    );
    assert!(!is_the_browser(Path::new("notepad.exe"), 200, 100));
}

// ── The cleanup record ──────────────────────────────────────────────────────

fn record(id: &str, browser: Option<ProcessIdentity>) -> BlankRecord {
    BlankRecord {
        id: id.to_owned(),
        folder: root().join(id),
        folio: ProcessIdentity {
            pid: 10,
            created: 1000,
        },
        browser,
    }
}

#[test]
fn a_record_reads_back_what_it_wrote() {
    for browser in [
        None,
        Some(ProcessIdentity {
            pid: 20,
            created: 2000,
        }),
    ] {
        let written = record("b1", browser);
        let text = written.to_text().expect("a writable record");
        assert_eq!(BlankRecord::parse(&text), Ok(written));
    }
    assert!(BlankRecord::parse("something else").is_err());
    assert!(BlankRecord::parse("folio-blank-browser 1\nid a\nid b\n").is_err());
    assert!(
        record("line\nbreak", None).to_text().is_err(),
        "a record that could not be read back is not written"
    );
}

#[test]
fn a_record_owns_only_its_own_folder_under_the_root() {
    assert!(record("b1", None).folder_is_its_own(&root()));
    let mut elsewhere = record("b1", None);
    elsewhere.folder = base().join("named").join("work");
    assert!(!elsewhere.folder_is_its_own(&root()));
    let mut climbing = record("..", None);
    climbing.folder = root().join("..");
    assert!(!climbing.folder_is_its_own(&root()));
    let mut spelled = record("b1", None);
    spelled.folder = root().join("x").join("..").join("B1");
    assert!(
        spelled.folder_is_its_own(&root()),
        "its own folder under another spelling"
    );
}

// ── The next start's sweep ──────────────────────────────────────────────────

/// A machine of records and folders, with what the sweep did to it.
#[derive(Default)]
struct Machine {
    records: Vec<(PathBuf, Result<String, String>)>,
    running_instances: Vec<ProcessIdentity>,
    /// Instances whose liveness cannot be told.
    unknown_instances: Vec<ProcessIdentity>,
    /// Folders a browser still holds.
    held_folders: BTreeSet<PathBuf>,
    browsers: Vec<ProcessIdentity>,
    folders: BTreeSet<PathBuf>,
    /// How many deletions of a folder fail before one succeeds.
    stubborn: usize,
    ended: Vec<ProcessIdentity>,
    deletions: usize,
    removed: Vec<PathBuf>,
}

impl Machine {
    fn with(records: &[BlankRecord]) -> Self {
        let mut machine = Self::default();
        for record in records {
            machine.records.push((
                blank_record_path(&root(), &record.id),
                Ok(record.to_text().expect("writable")),
            ));
            machine.folders.insert(record.folder.clone());
        }
        machine
    }
}

/// Sweep `machine` on a worker the thread door starts, as the product does; answer
/// the report and the machine.
fn swept<M: BlankSweepMachine + Send + 'static>(mut machine: M) -> (SweepReport, M) {
    crate::spawn_at_priority(
        "blank-sweep-test",
        crate::ThreadPriority::BelowNormal,
        move |worker| {
            let report = sweep_blank_records(worker, &mut machine, &root());
            (report, machine)
        },
    )
    .expect("the door starts a thread")
    .join()
    .expect("the worker did not panic")
}

impl BlankSweepMachine for Machine {
    fn records(&mut self, _: &WorkerCtx) -> Vec<(PathBuf, Result<String, String>)> {
        self.records.clone()
    }
    fn instance(&mut self, _: &WorkerCtx, folio: ProcessIdentity) -> SweepLiveness {
        if self.unknown_instances.contains(&folio) {
            SweepLiveness::Unknown("access is denied".into())
        } else if self.running_instances.contains(&folio) {
            SweepLiveness::Alive
        } else {
            SweepLiveness::Dead
        }
    }
    fn folder_in_use(&mut self, _: &WorkerCtx, folder: &Path) -> SweepLiveness {
        if self.held_folders.contains(folder) {
            SweepLiveness::Alive
        } else {
            SweepLiveness::Dead
        }
    }
    fn end_browser(&mut self, _: &WorkerCtx, browser: ProcessIdentity) -> BrowserEnd {
        if self.browsers.contains(&browser) {
            self.browsers.retain(|running| *running != browser);
            self.ended.push(browser);
            BrowserEnd::Ended
        } else {
            BrowserEnd::NotRunning
        }
    }
    fn delete_folder(&mut self, _: &WorkerCtx, folder: &Path) -> Result<(), String> {
        self.deletions += 1;
        if self.stubborn > 0 {
            self.stubborn -= 1;
            return Err("in use".into());
        }
        self.folders.remove(folder);
        Ok(())
    }
    fn remove_record(&mut self, record: &Path) -> Result<(), String> {
        self.removed.push(record.to_path_buf());
        Ok(())
    }
}

/// RED (plant 3) — **an orphan folder is removed at start.** A Folio that died
/// left a Blank browser running and its folder on disk; the next start ends that
/// browser (through its identity) and deletes the folder, then the record.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::an_orphan_blank_folder_is_removed_at_start`.
#[test]
fn an_orphan_blank_folder_is_removed_at_start() {
    let browser = ProcessIdentity {
        pid: 20,
        created: 2000,
    };
    let orphan = record("orphan", Some(browser));
    let mut machine = Machine::with(std::slice::from_ref(&orphan));
    machine.browsers.push(browser);
    let (report, machine) = swept(machine);
    assert_eq!(report.cleaned, vec![blank_record_path(&root(), "orphan")]);
    assert_eq!(machine.ended, vec![browser]);
    assert!(
        !machine.folders.contains(&orphan.folder),
        "the orphan's folder is gone"
    );
    assert_eq!(machine.removed, vec![blank_record_path(&root(), "orphan")]);
}

#[test]
fn a_record_of_a_folio_still_running_is_left_alone() {
    let theirs = record("theirs", None);
    let mut machine = Machine::with(std::slice::from_ref(&theirs));
    machine.running_instances.push(theirs.folio);
    let (report, machine) = swept(machine);
    assert_eq!(
        report.another_instance,
        vec![blank_record_path(&root(), "theirs")]
    );
    assert!(machine.folders.contains(&theirs.folder));
    assert_eq!(machine.deletions, 0);
    assert!(machine.removed.is_empty());
}

#[test]
fn a_record_naming_a_folder_that_is_not_its_own_deletes_nothing() {
    let mut foreign = record("b1", None);
    foreign.folder = base().join("named").join("work");
    let machine = Machine::with(std::slice::from_ref(&foreign));
    let (report, machine) = swept(machine);
    assert_eq!(report.left.len(), 1);
    assert!(machine.folders.contains(&foreign.folder));
    assert_eq!(machine.deletions, 0);
    assert!(
        machine.removed.is_empty(),
        "the record stays to say so again"
    );
}

#[test]
fn an_unreadable_record_is_left_and_said() {
    let mut machine = Machine::default();
    machine
        .records
        .push((blank_record_path(&root(), "x"), Ok("not a record".into())));
    let (report, machine) = swept(machine);
    assert_eq!(report.left.len(), 1);
    assert_eq!(machine.deletions, 0);
}

#[test]
fn a_folder_deletion_is_retried_and_a_stubborn_one_leaves_its_record() {
    let orphan = record("orphan", None);
    let mut machine = Machine::with(std::slice::from_ref(&orphan));
    machine.stubborn = FOLDER_DELETION_TRIES - 1;
    let (report, machine) = swept(machine);
    assert_eq!(report.cleaned.len(), 1, "the last try succeeded");
    assert_eq!(machine.deletions, FOLDER_DELETION_TRIES);

    let mut machine = Machine::with(std::slice::from_ref(&orphan));
    machine.stubborn = FOLDER_DELETION_TRIES;
    let (report, machine) = swept(machine);
    assert!(report.cleaned.is_empty());
    assert_eq!(report.left.len(), 1);
    assert!(
        machine.removed.is_empty(),
        "the record is removed last, and only once its folder is gone"
    );
}

#[test]
fn a_recorded_browser_that_will_not_exit_leaves_its_folder() {
    struct Holding(Machine);
    impl BlankSweepMachine for Holding {
        fn records(&mut self, worker: &WorkerCtx) -> Vec<(PathBuf, Result<String, String>)> {
            self.0.records(worker)
        }
        fn instance(&mut self, worker: &WorkerCtx, folio: ProcessIdentity) -> SweepLiveness {
            self.0.instance(worker, folio)
        }
        fn folder_in_use(&mut self, worker: &WorkerCtx, folder: &Path) -> SweepLiveness {
            self.0.folder_in_use(worker, folder)
        }
        fn end_browser(&mut self, _: &WorkerCtx, _: ProcessIdentity) -> BrowserEnd {
            BrowserEnd::StillRunning("did not exit".into())
        }
        fn delete_folder(&mut self, worker: &WorkerCtx, folder: &Path) -> Result<(), String> {
            self.0.delete_folder(worker, folder)
        }
        fn remove_record(&mut self, record: &Path) -> Result<(), String> {
            self.0.remove_record(record)
        }
    }
    let orphan = record(
        "orphan",
        Some(ProcessIdentity {
            pid: 20,
            created: 2000,
        }),
    );
    let machine = Holding(Machine::with(&[orphan]));
    let (report, machine) = swept(machine);
    assert_eq!(report.left.len(), 1);
    assert_eq!(machine.0.deletions, 0);
}

/// RED (plant 6) — Codex review of the branch, item 3: **a Folio whose liveness
/// cannot be told is not taken for dead** — an inaccessible live process is not a
/// dead one: its record and folder are left, and said.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_folio_that_cannot_be_looked_at_is_not_taken_for_dead`.
#[test]
fn a_folio_that_cannot_be_looked_at_is_not_taken_for_dead() {
    let theirs = record("theirs", None);
    let mut machine = Machine::with(std::slice::from_ref(&theirs));
    machine.unknown_instances.push(theirs.folio);
    let (report, machine) = swept(machine);
    assert_eq!(report.left.len(), 1, "{report:?}");
    assert!(report.left[0].1.contains("access is denied"));
    assert_eq!(machine.deletions, 0);
    assert!(machine.removed.is_empty());
}

/// Codex review of the branch, item 3: **a browser that cannot be told to be the
/// recorded one, or that runs on the folder though its identity was never
/// recorded** (Folio died between the browser's start and the record's rewrite),
/// leaves the folder and the record.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_folder_a_browser_still_holds_is_left`.
#[test]
fn a_folder_a_browser_still_holds_is_left() {
    let unrecorded = record("unrecorded", None);
    let mut machine = Machine::with(std::slice::from_ref(&unrecorded));
    machine.held_folders.insert(unrecorded.folder.clone());
    let (report, machine) = swept(machine);
    assert_eq!(report.left.len(), 1, "{report:?}");
    assert_eq!(machine.deletions, 0);

    struct Unreadable(Machine);
    impl BlankSweepMachine for Unreadable {
        fn records(&mut self, worker: &WorkerCtx) -> Vec<(PathBuf, Result<String, String>)> {
            self.0.records(worker)
        }
        fn instance(&mut self, worker: &WorkerCtx, folio: ProcessIdentity) -> SweepLiveness {
            self.0.instance(worker, folio)
        }
        fn folder_in_use(&mut self, worker: &WorkerCtx, folder: &Path) -> SweepLiveness {
            self.0.folder_in_use(worker, folder)
        }
        fn end_browser(&mut self, _: &WorkerCtx, _: ProcessIdentity) -> BrowserEnd {
            BrowserEnd::Unknown("access is denied".into())
        }
        fn delete_folder(&mut self, worker: &WorkerCtx, folder: &Path) -> Result<(), String> {
            self.0.delete_folder(worker, folder)
        }
        fn remove_record(&mut self, record: &Path) -> Result<(), String> {
            self.0.remove_record(record)
        }
    }
    let recorded = record(
        "recorded",
        Some(ProcessIdentity {
            pid: 20,
            created: 2000,
        }),
    );
    let (report, machine) = swept(Unreadable(Machine::with(&[recorded])));
    assert_eq!(report.left.len(), 1, "{report:?}");
    assert_eq!(machine.0.deletions, 0);
}

/// RED (brief plant: release the environment before `BrowserProcessExited`) — **a
/// Blank environment is held until its browser has exited**: its last pane leaving,
/// or a close for any other reason, starts the close and lets go of nothing; only
/// the exit does.
///
/// Run on macOS too: `cargo test -p bt-platform browser_environment::tests::a_closing_blank_holds_its_environment_until_its_browser_exits`.
#[test]
fn a_closing_blank_holds_its_environment_until_its_browser_exits() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Blank("b".into());
    let lifetime = live(&mut map, &blank("b", true), 7);
    assert!(map.attach_pane(&profile, lifetime));
    let entry = entry_of(&map, &profile);
    assert_eq!(map.detach_pane(&profile, entry), PaneLeft::LastOfBlank);
    assert_eq!(map.life(&profile), Some(EnvironmentLife::Closing));
    assert_eq!(
        map.environment(&profile),
        Some((7, lifetime)),
        "held while its browser may run"
    );
    assert!(!map.close(&profile, entry), "already closing");
    assert_eq!(map.environment(&profile), Some((7, lifetime)));
    map.exited(&profile, entry, None);
    assert_eq!(map.environment(&profile), None, "let go of once exited");
}

/// The runtime's floor (Codex review of the branch, item 10): the four numbers,
/// a channel's word after them ignored; anything else below every floor.
#[test]
fn a_runtime_below_the_floor_is_refused() {
    assert_eq!(BLANK_RUNTIME_FLOOR, [158, 0, 4370, 45]);
    for (version, meets) in [
        ("158.0.4370.45", true),
        ("158.0.4370.46", true),
        ("159.0.1.0 beta", true),
        ("158.0.4370.44", false),
        ("120.0.2210.91", false),
        ("158.0.4370", false),
        ("", false),
        ("x.y.z.w", false),
    ] {
        assert_eq!(
            runtime_meets_floor(version, BLANK_RUNTIME_FLOOR),
            meets,
            "{version:?}"
        );
    }
}
