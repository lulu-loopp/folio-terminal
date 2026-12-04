//! The rules of one environment per browser profile, with stand-ins for the engine
//! (0.5.0 ticket 6, contract C4): the map, the refusals, the lifetimes, the panes,
//! the cap, the overrides, the policies, the cleanup record and the next start's
//! sweep. `E` is a `u32` here; on Windows it is `ICoreWebView2Environment`.

use super::*;
use crate::admission::WorkerCtx;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

fn root() -> PathBuf {
    PathBuf::from("profiles-root").join("Blank")
}

fn own() -> EnvironmentRequest {
    EnvironmentRequest::own(PathBuf::from("folio-web"))
}

fn blank(id: &str, endpoint: bool) -> EnvironmentRequest {
    EnvironmentRequest::blank(
        id.to_owned(),
        root().join(id),
        blank_record_path(&root(), id),
        endpoint,
    )
}

fn named(id: &str) -> EnvironmentRequest {
    EnvironmentRequest::named(id.to_owned(), PathBuf::from("named").join(id))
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
    let thief = EnvironmentRequest::named("thief".into(), PathBuf::from("folio-web"));
    assert_eq!(
        map.admit(&thief),
        Err(EnvironmentRefusal::FolderInUse {
            holder: BrowserProfile::Own
        })
    );
    let blank_thief = EnvironmentRequest::blank(
        "b".into(),
        PathBuf::from("folio-web"),
        blank_record_path(&root(), "b"),
        true,
    );
    assert!(matches!(
        map.ask(&blank_thief, listener(&heard, "blank")),
        Err(EnvironmentRefusal::FolderInUse { .. })
    ));
    assert_eq!(map.blank_count(), 0, "a refused ask leaves no entry behind");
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

/// A runtime update reported by one pane invalidates every environment made no
/// later than that pane's, each once; an environment a sibling's rebuild already
/// made is left alone.
#[test]
fn a_runtime_update_invalidates_every_older_environment_once() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let own_lifetime = live(&mut map, &own(), 1);
    let named_lifetime = live(&mut map, &named("n"), 2);
    let blank_lifetime = live(&mut map, &blank("b", false), 3);
    let invalidated = map.invalidate_from_before(named_lifetime);
    assert_eq!(
        invalidated,
        vec![
            (BrowserProfile::Own, Invalidated::Forgotten),
            (BrowserProfile::Named("n".into()), Invalidated::Forgotten),
        ]
    );
    assert!(own_lifetime < named_lifetime && named_lifetime < blank_lifetime);
    assert!(
        map.environment(&BrowserProfile::Blank("b".into()))
            .is_some(),
        "an environment made after the reporter's is not its to invalidate"
    );
    let rebuilt = live(&mut map, &own(), 4);
    assert!(
        map.invalidate_from_before(named_lifetime).is_empty(),
        "a second report of the same update finds nothing older left"
    );
    assert!(map.environment(&BrowserProfile::Own) == Some((4, rebuilt)));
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

#[test]
fn a_lost_connection_closes_a_live_blank_environment_once() {
    let mut map = EnvironmentMap::<u32>::new(BLANK_ENVIRONMENT_CAP);
    let profile = BrowserProfile::Blank("b".into());
    live(&mut map, &blank("b", true), 1);
    let entry = map.entry_id(&profile).expect("an entry");
    assert!(map.close(&profile, entry));
    assert!(!map.close(&profile, entry), "already closing");
    assert!(!map.close(&profile, entry + 1), "another entry's close");
    map.exited(&profile, entry);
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
    map.exited(&exited, map.entry_id(&exited).expect("an entry"));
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
        Err(RemovalRefusal::BrowserRunning)
    );
    assert!(map.attach_pane(&profile, lifetime));
    assert_eq!(
        map.may_remove(&profile),
        Err(RemovalRefusal::InUse { panes: 1 })
    );
    let entry = map.entry_id(&profile).expect("an entry");
    map.detach_pane(&profile, entry);
    map.exited(&profile, entry);
    assert_eq!(map.may_remove(&profile), Ok(()));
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
    elsewhere.folder = PathBuf::from("named").join("work");
    assert!(!elsewhere.folder_is_its_own(&root()));
    let mut climbing = record("..", None);
    climbing.folder = root().join("..");
    assert!(!climbing.folder_is_its_own(&root()));
}

// ── The next start's sweep ──────────────────────────────────────────────────

/// A machine of records and folders, with what the sweep did to it.
#[derive(Default)]
struct Machine {
    records: Vec<(PathBuf, Result<String, String>)>,
    running_instances: Vec<ProcessIdentity>,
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
    fn instance_running(&mut self, _: &WorkerCtx, folio: ProcessIdentity) -> bool {
        self.running_instances.contains(&folio)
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
    foreign.folder = PathBuf::from("named").join("work");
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
        fn instance_running(&mut self, worker: &WorkerCtx, folio: ProcessIdentity) -> bool {
            self.0.instance_running(worker, folio)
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
