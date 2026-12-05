//! The calendar door (0.5.0 T-05-ICS-READER): which addresses are feeds, and the errands run on
//! real `folio-calendar` workers over a throwaway secret store (`SecretStore::throwaway`, a
//! keychain of the test's own on macOS, never the person's), the fetch a planted one that answers
//! from the fixtures and counts. No test here reaches a network.

use std::sync::atomic::AtomicUsize;
use std::sync::mpsc;

use super::*;

/// A private address in Google's shape, its token marked so a leak of it is found by a search.
const ADDRESS: &str = "webcal://calendar.example.com/calendar/ical/someone%40example.com/private-0a1b2c3d4e5f60718293a4b5c6d7e8f9/basic.ics";

/// The part of [`ADDRESS`] that opens the calendar.
const TOKEN: &str = "private-0a1b2c3d4e5f60718293a4b5c6d7e8f9";

/// The Google export fixture.
const GOOGLE: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/ics/google-export.ics"
));

/// RED — **what is a feed**: `https`, `webcal` and `webcals` in any case, a host with or without
/// `:443`, the query kept and the fragment left off; refused, each for its reason, are the
/// clear-text scheme, another port, a user name, an IPv6 literal, no scheme, a space, a query
/// with no path, and no host.
///
/// MUTATION: take `http://` as a feed — a calendar's private address would travel in the clear.
#[test]
fn a_feed_is_https_or_webcal_to_port_443_and_nothing_else() {
    let place = |address| feed_place(address).map(|place| (place.host, place.path));
    assert_eq!(
        place(ADDRESS),
        Some((
            "calendar.example.com",
            "/calendar/ical/someone%40example.com/private-0a1b2c3d4e5f60718293a4b5c6d7e8f9/basic.ics"
        ))
    );
    assert_eq!(
        place("  HTTPS://outlook.example.com:443/owa/calendar/x/reachcalendar.ics?a=1#top "),
        Some((
            "outlook.example.com",
            "/owa/calendar/x/reachcalendar.ics?a=1"
        ))
    );
    assert_eq!(
        place("webcals://ics.example.org"),
        Some(("ics.example.org", "/"))
    );
    assert_eq!(
        place("https://192.0.2.7/feed.ics"),
        Some(("192.0.2.7", "/feed.ics"))
    );
    for refused in [
        "http://calendar.example.com/basic.ics",
        "https://calendar.example.com:8443/basic.ics",
        "https://someone:secret@example.com/basic.ics",
        "https://[2001:db8::1]/basic.ics",
        "calendar.example.com/basic.ics",
        "https://calendar.example.com/a b.ics",
        "https://calendar.example.com?feed=1",
        "https:///basic.ics",
        "https://bad_host.example.com/basic.ics",
        "",
    ] {
        assert_eq!(feed_place(refused), None, "{refused}");
    }
}

/// RED — **nothing prints the address**: the secret's `Debug`, the place's `Debug` (the host
/// alone), an error's words, an outcome line.
#[test]
fn no_debug_and_no_error_carries_the_address() {
    let address = CalendarAddress::from_pasted(ADDRESS.to_owned());
    assert!(!format!("{address:?}").contains(TOKEN));
    let place = feed_place(ADDRESS).expect("a feed");
    let shown = format!("{place:?}");
    assert!(
        shown.contains("calendar.example.com") && !shown.contains(TOKEN),
        "{shown}"
    );
    for error in [
        CalendarError::NoAddress,
        CalendarError::AddressNotText,
        CalendarError::NotAFeed,
        CalendarError::Refused { status: 404 },
        CalendarError::TooLarge,
        CalendarError::Unreachable,
        CalendarError::NotACalendar(IcsRefusal::Malformed),
        CalendarError::Panicked,
    ] {
        assert!(!error.to_string().contains(TOKEN));
        assert!(!error.outcome_word().contains(TOKEN));
    }
}

/// What a planted fetch answers.
#[derive(Clone)]
enum Planted {
    /// A `200` with this body.
    Body(&'static [u8]),
    /// A refusal.
    Refusal(HttpsRefusal),
}

/// **A door of the test's own**: a throwaway store, a fetch answering what was planted and
/// counting, and the diagnostics lines kept.
struct TestCalendars {
    door: CalendarErrands,
    lines: Arc<Mutex<Vec<String>>>,
    fetched: Arc<AtomicUsize>,
    planted: Arc<Mutex<Planted>>,
    /// Every place the fetch was asked for, host and path, to show the request is the address.
    asked: Arc<Mutex<Vec<(String, String)>>>,
    _folder: crate::test_support::ScratchFolder,
}

impl TestCalendars {
    fn new(planted: Planted) -> Self {
        let folder = crate::test_support::ScratchFolder::create(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/tb-tests")
                .join(bt_testpath::unique_name("calendar-secrets")),
        );
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&lines);
        let fetched = Arc::new(AtomicUsize::new(0));
        let count = Arc::clone(&fetched);
        let planted = Arc::new(Mutex::new(planted));
        let answer = Arc::clone(&planted);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let asked_of = Arc::clone(&asked);
        let fetch: CalendarFetch = Arc::new(move |place: FeedPlace<'_>| {
            count.fetch_add(1, Ordering::SeqCst);
            asked_of
                .lock()
                .unwrap()
                .push((place.host.to_owned(), place.path.to_owned()));
            match answer.lock().unwrap().clone() {
                Planted::Body(body) => Ok(body.to_vec()),
                Planted::Refusal(refusal) => Err(refusal),
            }
        });
        let door = CalendarErrands::over(
            fetch,
            SecretStore::throwaway(&folder),
            Arc::new(move |line: &str| kept.lock().unwrap().push(line.to_owned())),
        );
        Self {
            door,
            lines,
            fetched,
            planted,
            asked,
            _folder: folder,
        }
    }

    /// The calendar `c1`, its address kept under its key.
    fn account(refresh: Duration) -> CalendarAccount {
        CalendarAccount {
            id: "c1".to_owned(),
            generation: 1,
            host: "calendar.example.com".to_owned(),
            address_key: crate::connector_accounts::address_key_of("c1").expect("a key"),
            refresh,
        }
    }

    /// Run one errand and wait for its answer, which its worker always sends: the errand's own
    /// outcome, or `Panicked` from the worker's boundary. A blocking receive, not a deadline:
    /// the test watchdog is the bound.
    fn run(
        &self,
        account: &CalendarAccount,
        errand: CalendarErrand,
    ) -> Result<CalendarAnswer, CalendarError> {
        let (sent, answer) = mpsc::channel();
        self.door
            .begin_calendar_errand(account.clone(), errand, move |outcome| {
                let _ = sent.send(outcome);
            })
            .expect("the door starts the errand");
        answer.recv().expect("the errand answers")
    }

    /// Keep [`ADDRESS`] for `account`.
    fn keep(&self, account: &CalendarAccount) {
        assert!(matches!(
            self.run(
                account,
                CalendarErrand::KeepAddress {
                    address: CalendarAddress::from_pasted(ADDRESS.to_owned()),
                },
            ),
            Ok(CalendarAnswer::AddressKept)
        ));
    }

    /// Every diagnostics line so far.
    fn lines(&self) -> Vec<String> {
        self.lines.lock().unwrap().clone()
    }
}

/// RED — **Test fetches the kept address and reads it**: the request is the address's host and
/// path (the `webcal` scheme read as HTTPS), the answer the feed's events, the word `Reachable`,
/// and the diagnostics line names the host and the count — never the address.
///
/// MUTATION (plant P-a): log the place the fetch was made at (`{place:?}` with the path, or the
/// address) in the outcome line — the token is in the log.
#[test]
fn test_reads_the_kept_feed_and_the_log_names_the_host_alone() {
    let calendars = TestCalendars::new(Planted::Body(GOOGLE));
    let account = TestCalendars::account(Duration::from_secs(1800));
    calendars.keep(&account);
    let outcome = calendars.run(&account, CalendarErrand::Test);
    let Ok(CalendarAnswer::Read { events }) = &outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(
        *events, 5,
        "the export's five series, its two overrides inside the first"
    );
    assert_eq!(
        CalendarTestOutcome::of(&outcome),
        CalendarTestOutcome::Reachable
    );
    assert_eq!(
        calendars.asked.lock().unwrap().as_slice(),
        [(
            "calendar.example.com".to_owned(),
            "/calendar/ical/someone%40example.com/private-0a1b2c3d4e5f60718293a4b5c6d7e8f9/basic.ics"
                .to_owned()
        )]
    );
    let lines = calendars.lines();
    assert_eq!(
        lines,
        [
            "calendar: keep-address at the secret store: kept",
            "calendar: test at calendar.example.com: read, 5 events",
        ]
    );
    for line in &lines {
        assert!(
            !line.contains(TOKEN) && !line.contains("/calendar/ical"),
            "{line}"
        );
    }
}

/// RED — **Test says one of four words, and never a provider's**: a status is `Refused`, a body
/// past the cap or not a calendar is `Not a calendar`, no answer is `Unreachable` — and the
/// system's sentence for no answer, which may quote the address, is in no line and no word.
///
/// MUTATION (plant P-d): carry the system's sentence into the error (`Unreachable(String)`) and
/// the outcome line — the token is in the log.
#[test]
fn a_refused_fetch_is_a_word_of_folios_and_no_provider_text() {
    let sentence = format!(
        "NSURLErrorDomain -1003: A server with the specified hostname could not be found. ({ADDRESS})"
    );
    for (planted, word, line) in [
        (
            Planted::Refusal(HttpsRefusal::Status(404)),
            CalendarTestOutcome::Refused,
            "failed: refused-404",
        ),
        (
            Planted::Refusal(HttpsRefusal::Body(
                "the body is longer than the cap".to_owned(),
            )),
            CalendarTestOutcome::NotACalendar,
            "failed: too-large",
        ),
        (
            Planted::Refusal(HttpsRefusal::NoAnswer(sentence.clone())),
            CalendarTestOutcome::Unreachable,
            "failed: unreachable",
        ),
        (
            Planted::Body(b"<!DOCTYPE html><html><body>Sign in</body></html>"),
            CalendarTestOutcome::NotACalendar,
            "failed: not-a-calendar",
        ),
    ] {
        let calendars = TestCalendars::new(planted);
        let account = TestCalendars::account(Duration::from_secs(1800));
        calendars.keep(&account);
        let outcome = calendars.run(&account, CalendarErrand::Test);
        assert_eq!(CalendarTestOutcome::of(&outcome), word, "{outcome:?}");
        let said = calendars.lines();
        assert_eq!(
            said.last().map(String::as_str),
            Some(format!("calendar: test at calendar.example.com: {line}").as_str())
        );
        let error = outcome.expect_err("refused");
        for text in said.iter().map(String::as_str).chain([
            error.to_string().as_str(),
            error.outcome_word().as_str(),
            word.text(),
        ]) {
            assert!(
                !text.contains(TOKEN) && !text.contains("NSURLErrorDomain"),
                "{text}"
            );
        }
    }
}

/// RED — **a calendar with no address kept is refused before anything is sent.**
#[test]
fn no_address_kept_is_refused_before_a_fetch() {
    let calendars = TestCalendars::new(Planted::Body(GOOGLE));
    let account = TestCalendars::account(Duration::from_secs(1800));
    let outcome = calendars.run(&account, CalendarErrand::Test);
    assert_eq!(outcome.as_ref().err(), Some(&CalendarError::NoAddress));
    assert_eq!(
        CalendarTestOutcome::of(&outcome),
        CalendarTestOutcome::Refused
    );
    assert_eq!(calendars.fetched.load(Ordering::SeqCst), 0);
}

/// RED — **the model the tools read**: the occurrences of a window, and when the feed was
/// fetched; a second read inside the refresh is answered from the copy held, with the time of
/// that fetch; a read past the refresh, under another generation, or after the address was
/// replaced fetches again; a forgotten address holds no copy.
///
/// MUTATION: answer from the copy whatever its generation — a calendar whose address was
/// replaced answers the old feed.
#[test]
fn events_are_answered_from_the_copy_held_for_the_refresh() {
    let calendars = TestCalendars::new(Planted::Body(GOOGLE));
    let account = TestCalendars::account(Duration::from_secs(1800));
    calendars.keep(&account);
    // 1–31 March 2026, UTC.
    let (from, to) = (1_772_323_200, 1_775_001_600);
    let events = |outcome: Result<CalendarAnswer, CalendarError>| match outcome {
        Ok(CalendarAnswer::Events(events)) => events,
        other => panic!("{other:?}"),
    };
    let first = events(calendars.run(&account, CalendarErrand::Events { from, to }));
    assert!(!first.from_copy);
    assert!(!first.between.occurrences.is_empty() && !first.between.cut);
    assert_eq!(calendars.fetched.load(Ordering::SeqCst), 1);
    let second = events(calendars.run(&account, CalendarErrand::Events { from, to }));
    assert!(second.from_copy);
    assert_eq!(
        second.fetched_at, first.fetched_at,
        "the copy says when it was fetched"
    );
    assert_eq!(second.between, first.between);
    assert_eq!(calendars.fetched.load(Ordering::SeqCst), 1);

    let stale = TestCalendars::account(Duration::ZERO);
    assert!(!events(calendars.run(&stale, CalendarErrand::Events { from, to })).from_copy);
    assert_eq!(calendars.fetched.load(Ordering::SeqCst), 2);
    let renewed = CalendarAccount {
        generation: 2,
        ..TestCalendars::account(Duration::from_secs(1800))
    };
    assert!(!events(calendars.run(&renewed, CalendarErrand::Events { from, to })).from_copy);
    assert_eq!(calendars.fetched.load(Ordering::SeqCst), 3);

    calendars.keep(&renewed);
    *calendars.planted.lock().unwrap() = Planted::Refusal(HttpsRefusal::Status(404));
    assert_eq!(
        calendars
            .run(&renewed, CalendarErrand::Events { from, to })
            .err(),
        Some(CalendarError::Refused { status: 404 }),
        "a replaced address is fetched, not answered from the old copy"
    );
    assert!(matches!(
        calendars.run(&renewed, CalendarErrand::ForgetAddress),
        Ok(CalendarAnswer::AddressForgotten(true))
    ));
    assert!(matches!(
        calendars.run(&renewed, CalendarErrand::HasAddress),
        Ok(CalendarAnswer::AddressThere(false))
    ));
    for line in calendars.lines() {
        assert!(!line.contains(TOKEN), "{line}");
    }
}

/// RED — **the door holds at most its ceiling**: one errand more is refused at the door and its
/// answer is never called.
#[test]
fn the_door_refuses_past_its_ceiling() {
    let calendars = TestCalendars::new(Planted::Body(GOOGLE));
    let account = TestCalendars::account(Duration::from_secs(1800));
    calendars
        .door
        .out
        .store(CALENDAR_ERRANDS_CEILING, Ordering::SeqCst);
    assert_eq!(
        calendars
            .door
            .begin_calendar_errand(account, CalendarErrand::Test, |_| {
                panic!("a refused errand is never answered")
            }),
        Err(CalendarNotStarted::Busy)
    );
    calendars.door.out.store(0, Ordering::SeqCst);
}

/// RED (review P2-8) — **a fetch that was out when the address was forgotten leaves no copy**:
/// the fetch is held until the forget has finished, then let go; it answers its own requester,
/// and the next read finds no address rather than the copy that fetch would have held.
///
/// MUTATION: hold what a fetch read whatever the epoch — the next read is answered from the
/// copy of a calendar whose address is gone.
#[test]
fn a_fetch_out_while_the_address_is_forgotten_leaves_no_copy() {
    let folder = crate::test_support::ScratchFolder::create(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tb-tests")
            .join(bt_testpath::unique_name("calendar-race")),
    );
    let (started, fetch_started) = mpsc::channel::<()>();
    let (let_go, released) = mpsc::channel::<()>();
    let started = Mutex::new(started);
    let released = Mutex::new(released);
    let fetch: CalendarFetch = Arc::new(move |_place: FeedPlace<'_>| {
        started.lock().unwrap().send(()).unwrap();
        released.lock().unwrap().recv().unwrap();
        Ok(GOOGLE.to_vec())
    });
    let door = CalendarErrands::over(
        fetch,
        SecretStore::throwaway(&folder),
        Arc::new(|_line: &str| {}),
    );
    let account = TestCalendars::account(Duration::from_secs(1800));
    let run = |errand: CalendarErrand| {
        let (sent, answer) = mpsc::channel();
        door.begin_calendar_errand(account.clone(), errand, move |outcome| {
            let _ = sent.send(outcome);
        })
        .expect("the door starts the errand");
        answer
    };
    assert!(matches!(
        run(CalendarErrand::KeepAddress {
            address: CalendarAddress::from_pasted(ADDRESS.to_owned()),
        })
        .recv()
        .unwrap(),
        Ok(CalendarAnswer::AddressKept)
    ));
    let (from, to) = (1_772_323_200, 1_775_001_600);
    let out = run(CalendarErrand::Events { from, to });
    fetch_started.recv().unwrap();
    assert!(matches!(
        run(CalendarErrand::ForgetAddress).recv().unwrap(),
        Ok(CalendarAnswer::AddressForgotten(true))
    ));
    let_go.send(()).unwrap();
    assert!(
        matches!(out.recv().unwrap(), Ok(CalendarAnswer::Events(events)) if !events.from_copy),
        "the fetch that was out answers its own requester"
    );
    assert_eq!(
        run(CalendarErrand::Events { from, to })
            .recv()
            .unwrap()
            .err(),
        Some(CalendarError::NoAddress),
        "no copy of a forgotten calendar is held"
    );
    drop(door);
    drop(folder);
}

/// RED (review r2 P2-4) — **of two fetches out at once, the later one's feed is held**: an
/// `Events` fetch is held while a `Test` begun after it reads a newer feed; let go, the older
/// fetch answers its own requester and the next `Events` is answered from the newer copy.
///
/// MUTATION: hold what any fetch read while the address stands — the older feed replaces the
/// newer one, with a fresh time, and the next read is answered from it.
#[test]
fn an_older_fetch_does_not_replace_a_newer_ones_feed() {
    const NEWER: &[u8] = b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n\
UID:newer@example.com\r\nDTSTART:20260310T100000Z\r\nDTEND:20260310T110000Z\r\n\
SUMMARY:newer\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let folder = crate::test_support::ScratchFolder::create(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tb-tests")
            .join(bt_testpath::unique_name("calendar-order")),
    );
    let (started, fetch_started) = mpsc::channel::<()>();
    let (let_go, released) = mpsc::channel::<()>();
    let started = Mutex::new(started);
    let released = Mutex::new(released);
    let fetches = AtomicUsize::new(0);
    let fetch: CalendarFetch = Arc::new(move |_place: FeedPlace<'_>| {
        if fetches.fetch_add(1, Ordering::SeqCst) == 0 {
            started.lock().unwrap().send(()).unwrap();
            released.lock().unwrap().recv().unwrap();
            Ok(GOOGLE.to_vec())
        } else {
            Ok(NEWER.to_vec())
        }
    });
    let door = CalendarErrands::over(
        fetch,
        SecretStore::throwaway(&folder),
        Arc::new(|_line: &str| {}),
    );
    let account = TestCalendars::account(Duration::from_secs(1800));
    let run = |errand: CalendarErrand| {
        let (sent, answer) = mpsc::channel();
        door.begin_calendar_errand(account.clone(), errand, move |outcome| {
            let _ = sent.send(outcome);
        })
        .expect("the door starts the errand");
        answer
    };
    assert!(matches!(
        run(CalendarErrand::KeepAddress {
            address: CalendarAddress::from_pasted(ADDRESS.to_owned()),
        })
        .recv()
        .unwrap(),
        Ok(CalendarAnswer::AddressKept)
    ));
    let (from, to) = (1_772_323_200, 1_775_001_600);
    let older = run(CalendarErrand::Events { from, to });
    fetch_started.recv().unwrap();
    assert!(matches!(
        run(CalendarErrand::Test).recv().unwrap(),
        Ok(CalendarAnswer::Read { events: 1 })
    ));
    let_go.send(()).unwrap();
    assert!(
        matches!(older.recv().unwrap(), Ok(CalendarAnswer::Events(events)) if !events.from_copy),
        "the older fetch answers its own requester"
    );
    match run(CalendarErrand::Events { from, to }).recv().unwrap() {
        Ok(CalendarAnswer::Events(events)) => {
            assert!(
                events.from_copy,
                "the next read is answered from the copy held"
            );
            let summaries: Vec<&str> = events
                .between
                .occurrences
                .iter()
                .map(|occurrence| occurrence.summary.as_str())
                .collect();
            assert_eq!(summaries, vec!["newer"], "the newer feed is the one held");
        }
        other => panic!("{other:?}"),
    }
    drop(door);
    drop(folder);
}
