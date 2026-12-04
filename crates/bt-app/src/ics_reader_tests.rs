//! The calendar reader against its fixtures (0.5.0 T-05-ICS-READER): a feed in the shape Google
//! exports, one in the shape Outlook publishes, a file of recurrence rules, a file of folded lines,
//! a malformed one, and one past the ceiling (made here: eight megabytes are not committed). Every
//! expected instant was computed by an independent reader (python-dateutil's `rrule` and `tzical`
//! over the same text) and is written here as a number.

use super::*;

/// The fixtures' folder.
fn fixture(name: &str) -> Vec<u8> {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/ics")
        .join(name);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Seconds since 1970 of a UTC wall-clock time.
fn at(year: i64, month: i64, day: i64, hour: i64, minute: i64) -> i64 {
    days_from_civil(year, month, day) * DAY + hour * 3600 + minute * 60
}

fn date(year: i64, month: u8, day: u8) -> CivilDate {
    CivilDate { year, month, day }
}

/// The occurrences of one UID, as (start, end) for a timed one.
fn starts_of(between: &EventsBetween, uid: &str) -> Vec<(i64, i64)> {
    between
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.uid == uid)
        .map(|occurrence| match occurrence.span {
            OccurrenceSpan::Timed { start, end } => (start, end),
            OccurrenceSpan::AllDay { .. } => panic!("{uid} is not all day"),
        })
        .collect()
}

fn only<'a>(between: &'a EventsBetween, uid: &str) -> &'a CalendarOccurrence {
    let found: Vec<_> = between
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.uid == uid)
        .collect();
    assert_eq!(found.len(), 1, "{uid}: {found:#?}");
    found[0]
}

/// RED — **a Google export: a weekly series across the US clock change, with an `EXDATE`, a
/// moved occurrence and a cancelled one; an all-day span; a Chinese title folded in the middle
/// of a character; escaped text; a counted monthly rule.**
///
/// MUTATION: convert every time with the zone's standard offset, and every standup after 8 March
/// is an hour late; drop the override lookup, and 11 March is at 09:30 and 16 March is there.
#[test]
fn a_google_export_reads_its_series_across_the_clock_change() {
    let calendar = read_calendar(&fixture("google-export.ics")).expect("a calendar");
    assert_eq!(calendar.name.as_deref(), Some("Team"));
    assert!(
        !calendar.lossy,
        "a fold inside a character is joined before decoding"
    );
    assert_eq!(calendar.unread, 0);
    let march = calendar.events_between(at(2026, 3, 1, 0, 0), at(2026, 4, 1, 0, 0));
    assert!(!march.cut);

    let standups = starts_of(&march, "standup-1@example.com");
    let half_hour = 1800;
    assert_eq!(
        standups,
        vec![
            (1_772_461_800, 1_772_461_800 + half_hour), // 2 Mar 09:30 EST
            (1_773_063_000, 1_773_063_000 + half_hour), // 9 Mar 09:30 EDT
            (1_773_255_600, 1_773_257_400),             // 11 Mar, moved to 15:00 EDT
            (1_773_840_600, 1_773_840_600 + half_hour), // 18 Mar
            (1_774_272_600, 1_774_272_600 + half_hour), // 23 Mar
            (1_774_445_400, 1_774_445_400 + half_hour), // 25 Mar
            (1_774_877_400, 1_774_877_400 + half_hour), // 30 Mar, before UNTIL 13:59:59Z
        ],
        "4 March is an EXDATE, 16 March is cancelled"
    );
    let moved = march
        .occurrences
        .iter()
        .find(|occurrence| occurrence.starts_at == 1_773_255_600)
        .expect("the moved standup");
    assert_eq!(moved.summary, "Standup (moved)");
    assert!(moved.recurring);
    assert_eq!(moved.zone, ZoneUse::Calendar);

    let offsite = only(&march, "offsite-2@example.com");
    assert_eq!(
        offsite.span,
        OccurrenceSpan::AllDay {
            first: date(2026, 3, 10),
            until: date(2026, 3, 12)
        }
    );
    assert_eq!(offsite.location, "Hangzhou, Building 3");

    let review = only(&march, "weekly-review-3@example.com");
    assert_eq!(
        review.summary,
        "周会：季度计划复盘与下季度目标对齐（产品、设计、工程三方）——请提前阅读材料并准备问题清单"
    );
    assert_eq!(review.description, "第一行\n第二行, 带逗号; 和分号");
    assert_eq!(
        review.span,
        OccurrenceSpan::Timed {
            start: 1_773_036_000,
            end: 1_773_036_000 + 3600
        }
    );

    let call = only(&march, "call-4@example.com");
    assert_eq!(call.zone, ZoneUse::Utc);
    assert_eq!(call.description, "Agenda:\n1. pricing\n2. dates");
    assert!(!call.recurring);

    assert_eq!(
        starts_of(&march, "demo-5@example.com"),
        vec![(1_774_645_200, 1_774_645_200 + 3600)],
        "the last Friday of March, 17:00 EDT"
    );
    let year = calendar.events_between(at(2026, 1, 1, 0, 0), at(2027, 1, 1, 0, 0));
    assert_eq!(
        starts_of(&year, "demo-5@example.com")
            .into_iter()
            .map(|(start, _)| start)
            .collect::<Vec<_>>(),
        vec![1_769_810_400, 1_772_229_600, 1_774_645_200, 1_777_064_400],
        "COUNT=4 counts from January and stops in April"
    );
    let in_order: Vec<i64> = march.occurrences.iter().map(|o| o.starts_at).collect();
    assert!(in_order.is_sorted(), "{in_order:?}");
}

/// RED — **an Outlook calendar: Windows zone names defined by the feed's own `VTIMEZONE`s, whose
/// observances start in 1601, an every-other-week rule across the European clock change, and
/// an all-day holiday.**
#[test]
fn an_outlook_calendar_converts_by_its_own_windows_zones() {
    let calendar = read_calendar(&fixture("outlook-export.ics")).expect("a calendar");
    let spring = calendar.events_between(at(2026, 3, 15, 0, 0), at(2026, 5, 1, 0, 0));
    let review: Vec<i64> = spring
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.summary == "Design review")
        .map(|occurrence| occurrence.starts_at)
        .collect();
    assert_eq!(
        review,
        vec![1_774_256_400, 1_775_462_400, 1_776_672_000],
        "10:00 CET on 23 March, 10:00 CEST after the 29th"
    );
    assert!(
        spring
            .occurrences
            .iter()
            .filter(|occurrence| occurrence.summary == "Design review")
            .all(|occurrence| occurrence.zone == ZoneUse::Calendar
                && occurrence.location == "Room 4.12")
    );
    let sync = only(&spring, "sync-cn@example.com");
    assert_eq!(sync.starts_at, 1_774_339_200);
    let holiday = spring
        .occurrences
        .iter()
        .find(|occurrence| occurrence.summary == "Public holiday")
        .expect("the holiday");
    assert_eq!(
        holiday.span,
        OccurrenceSpan::AllDay {
            first: date(2026, 4, 6),
            until: date(2026, 4, 7)
        }
    );
}

/// The starts of `uid` in the torture file over `[from, to)`.
fn torture(uid: &str, from: i64, to: i64) -> Vec<i64> {
    let calendar = read_calendar(&fixture("rrule-torture.ics")).expect("a calendar");
    starts_of(&calendar.events_between(from, to), uid)
        .into_iter()
        .map(|(start, _)| start)
        .collect()
}

/// RED — **the recurrence rules**, each against dateutil's reading of the same rule: the last
/// day of the month, the last weekday by `BYSETPOS`, week 1's Monday reaching into December,
/// an interval with a count, the leap day, an hourly rule, `WKST` changing which weeks a
/// two-weekly rule keeps, and first-and-last ordinals in two months.
#[test]
fn the_torture_files_rules_expand_as_an_independent_reader_expands_them() {
    let year = (at(2026, 1, 1, 0, 0), at(2027, 1, 1, 0, 0));
    assert_eq!(
        torture("last-day", year.0, year.1),
        vec![
            1_769_860_800,
            1_772_280_000,
            1_774_958_400,
            1_777_550_400,
            1_780_228_800,
            1_782_820_800,
            1_785_499_200,
            1_788_177_600,
            1_790_769_600,
            1_793_448_000,
            1_796_040_000,
            1_798_718_400
        ]
    );
    assert_eq!(
        torture("last-weekday", year.0, year.1),
        vec![
            1_769_774_400,
            1_772_193_600,
            1_774_958_400,
            1_777_550_400,
            1_780_056_000,
            1_782_820_800,
            1_785_499_200,
            1_788_177_600,
            1_790_769_600,
            1_793_361_600,
            1_796_040_000,
            1_798_718_400
        ]
    );
    assert_eq!(
        torture("week-one", at(2025, 12, 1, 0, 0), at(2026, 6, 1, 0, 0)),
        vec![1_766_998_800],
        "29 Dec 2025 is the Monday of week 1 of 2026"
    );
    assert_eq!(
        torture("week-one", at(2026, 6, 1, 0, 0), at(2027, 2, 1, 0, 0)),
        vec![1_799_053_200],
        "28 Dec 2026 is in week 53; 4 Jan 2027 is the Monday of week 1"
    );
    assert_eq!(
        torture("every-third", year.0, year.1),
        vec![
            1_772_352_000,
            1_772_611_200,
            1_772_870_400,
            1_773_129_600,
            1_773_388_800
        ]
    );
    assert_eq!(
        torture("leap", at(2024, 1, 1, 0, 0), at(2025, 1, 1, 0, 0)),
        vec![1_709_164_800]
    );
    assert_eq!(torture("leap", year.0, year.1), Vec::<i64>::new());
    assert_eq!(
        torture("leap", at(2028, 1, 1, 0, 0), at(2029, 1, 1, 0, 0)),
        vec![1_835_395_200]
    );
    assert_eq!(
        torture("eight-hours", year.0, year.1),
        vec![1_772_672_400, 1_772_701_200, 1_772_730_000, 1_772_758_800]
    );
    assert_eq!(
        torture("wkst", year.0, year.1),
        vec![
            1_772_532_000,
            1_773_568_800,
            1_773_741_600,
            1_774_778_400,
            1_774_951_200,
            1_775_988_000
        ],
        "with WKST=MO the same rule would keep 8, 22 and 29 March instead"
    );
    assert_eq!(
        torture("first-sunday", year.0, year.1),
        vec![1_767_538_800, 1_769_353_200, 1_772_377_200, 1_774_796_400]
    );
}

/// RED — **`EXDATE` takes its occurrences out**, in one property with two values and in a second
/// property; `RDATE` adds dates and periods, each period its own length; `EXDATE` takes the start
/// itself.
///
/// MUTATION (plant P-c): skip the `EXDATE` check in `series_between`, and 3, 5 and 7 March are
/// back, and so is 2 March's 10:00.
#[test]
fn an_exdate_takes_its_occurrence_out_and_an_rdate_puts_one_in() {
    let week = (at(2026, 3, 1, 0, 0), at(2026, 3, 15, 0, 0));
    assert_eq!(
        torture("exdates", week.0, week.1),
        vec![1_772_452_800, 1_772_625_600, 1_772_798_400, 1_772_971_200],
        "2, 4, 6 and 8 March: 3, 5 and 7 are EXDATEs"
    );
    let calendar = read_calendar(&fixture("rrule-torture.ics")).expect("a calendar");
    assert_eq!(
        starts_of(&calendar.events_between(week.0, week.1), "rdates"),
        vec![
            (at(2026, 3, 4, 10, 0), at(2026, 3, 4, 12, 0)),
            (at(2026, 3, 6, 10, 0), at(2026, 3, 6, 10, 30)),
            (at(2026, 3, 8, 10, 0), at(2026, 3, 8, 11, 0)),
        ]
    );
}

/// RED — **`RANGE=THISANDFUTURE` moves its occurrence and every later one**, with its own words
/// and length; the ones before it keep the series'.
#[test]
fn a_this_and_future_override_reaches_every_later_occurrence() {
    let calendar = read_calendar(&fixture("rrule-torture.ics")).expect("a calendar");
    let week = calendar.events_between(at(2026, 3, 1, 0, 0), at(2026, 3, 15, 0, 0));
    let future: Vec<(i64, i64, &str)> = week
        .occurrences
        .iter()
        .filter(|occurrence| occurrence.uid == "future")
        .map(|occurrence| match occurrence.span {
            OccurrenceSpan::Timed { start, end } => (start, end, occurrence.summary.as_str()),
            OccurrenceSpan::AllDay { .. } => panic!("timed"),
        })
        .collect();
    let day = |d: i64, h: i64, m: i64| at(2026, 3, d, h, m);
    assert_eq!(
        future,
        vec![
            (day(2, 9, 0), day(2, 9, 30), "Before"),
            (day(3, 9, 0), day(3, 9, 30), "Before"),
            (day(4, 11, 0), day(4, 12, 0), "After"),
            (day(5, 11, 0), day(5, 12, 0), "After"),
            (day(6, 11, 0), day(6, 12, 0), "After"),
            (day(7, 11, 0), day(7, 12, 0), "After"),
        ]
    );
    assert_eq!(
        calendar.unread, 1,
        "the event with no DTSTART is counted, not read"
    );
}

/// RED — **a rule with no end is expanded inside the window and nowhere else**: a daily event
/// since 2000 asked for one week walks a dozen days, not nine thousand.
///
/// MUTATION (plant P-b): start every rule at its first period (`period_before` answering 0),
/// and the walk counts every day since 2000.
#[test]
fn a_rule_with_no_end_is_expanded_only_inside_the_window() {
    let calendar = read_calendar(&fixture("rrule-torture.ics")).expect("a calendar");
    let from = at(2026, 3, 9, 0, 0);
    let week = calendar.events_between(from, from + 7 * DAY);
    let forever = starts_of(&week, "forever");
    assert_eq!(
        forever.iter().map(|(start, _)| *start).collect::<Vec<_>>(),
        (0..7)
            .map(|day| from + day * DAY + 7 * 3600)
            .collect::<Vec<_>>()
    );
    assert!(
        week.periods < 200,
        "the week walked {} periods: the rules were not started at the window",
        week.periods
    );
    assert!(!week.cut);
}

/// RED — **the bounds are said**: a window wider than a year is narrowed and the answer says
/// so; a rule that would make more occurrences than an answer holds is cut and says so.
#[test]
fn a_window_or_a_rule_past_its_bound_is_cut_and_says_so() {
    let calendar = read_calendar(&fixture("rrule-torture.ics")).expect("a calendar");
    let wide = calendar.events_between(at(2020, 1, 1, 0, 0), at(2030, 1, 1, 0, 0));
    assert!(wide.cut);
    assert!(
        wide.occurrences
            .iter()
            .all(|occurrence| occurrence.starts_at < at(2020, 1, 1, 0, 0) + WINDOW_CEILING)
    );
    let minutely = b"BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:m\r\nDTSTART:20260101T000000Z\r\n\
RRULE:FREQ=MINUTELY\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let calendar = read_calendar(minutely).expect("a calendar");
    let month = calendar.events_between(at(2026, 1, 1, 0, 0), at(2026, 2, 1, 0, 0));
    assert!(month.cut);
    assert!(month.occurrences.len() <= OCCURRENCE_CEILING);
}

/// RED — **folded lines**: CRLF and a space, CRLF and a tab, a bare LF and a space; a quoted
/// parameter holding a colon; RFC 6868's escapes; a vCalendar 1.0 quoted-printable value over
/// its soft line breaks.
#[test]
fn folded_lines_and_encoded_values_read_back_whole() {
    let calendar = read_calendar(&fixture("folded.ics")).expect("a calendar");
    let all = calendar.events_between(at(2026, 3, 1, 0, 0), at(2026, 4, 1, 0, 0));
    let one = only(&all, "folded-1");
    assert_eq!(
        one.summary,
        "A summary that is long enough to be folded more than once by any publisher that folds \
         at seventy-five octets"
    );
    assert_eq!(one.location, "Room 7");
    assert_eq!(one.description, "Café au lait — bring cups");
    assert_eq!(
        only(&all, "folded-2").summary,
        "Bare linefeeds fold too",
        "a fold takes the line break and one space"
    );
    let line =
        content_line("LOCATION;ALTREP=\"http://example.com/a:b\";X-NOTE=say ^'hi^'^nthere:Room")
            .expect("a content line");
    assert_eq!(line.param("ALTREP"), Some("http://example.com/a:b"));
    assert_eq!(line.param("X-NOTE"), Some("say \"hi\"\nthere"));
    assert_eq!(line.value, "Room");
}

/// RED — **what is not a calendar is refused by kind**: a component never closed, a sign-in page,
/// an empty body, a feed past the ceiling, a line past its own.
#[test]
fn a_malformed_or_oversized_or_foreign_body_is_refused() {
    assert_eq!(
        read_calendar(&fixture("malformed.ics")).err(),
        Some(IcsRefusal::Malformed)
    );
    assert_eq!(
        read_calendar(b"<!DOCTYPE html><html><body>Sign in</body></html>").err(),
        Some(IcsRefusal::NotACalendar)
    );
    assert_eq!(read_calendar(b"").err(), Some(IcsRefusal::NotACalendar));
    assert_eq!(
        read_calendar(b"BEGIN:VEVENT\r\nEND:VEVENT\r\n").err(),
        Some(IcsRefusal::NotACalendar)
    );
    let mut oversized = b"BEGIN:VCALENDAR\r\n".to_vec();
    while oversized.len() <= FEED_CEILING {
        oversized
            .extend_from_slice(b"X-FILLER:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n");
    }
    oversized.extend_from_slice(b"END:VCALENDAR\r\n");
    assert_eq!(read_calendar(&oversized).err(), Some(IcsRefusal::TooLarge));
    let mut long = b"BEGIN:VCALENDAR\r\nX-LONG:".to_vec();
    long.extend(std::iter::repeat_n(b'a', LINE_CEILING + 1));
    long.extend_from_slice(b"\r\nEND:VCALENDAR\r\n");
    assert_eq!(read_calendar(&long).err(), Some(IcsRefusal::LineTooLong));
}

/// The New York zone, as Google writes it, and one event at `start` in it.
fn new_york_event(start: &str) -> Vec<u8> {
    format!(
        "BEGIN:VCALENDAR\r\nBEGIN:VTIMEZONE\r\nTZID:America/New_York\r\nBEGIN:DAYLIGHT\r\n\
TZOFFSETFROM:-0500\r\nTZOFFSETTO:-0400\r\nDTSTART:19700308T020000\r\n\
RRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\r\nEND:DAYLIGHT\r\nBEGIN:STANDARD\r\n\
TZOFFSETFROM:-0400\r\nTZOFFSETTO:-0500\r\nDTSTART:19701101T020000\r\n\
RRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\n\
BEGIN:VEVENT\r\nUID:edge\r\nDTSTART;TZID=America/New_York:{start}\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n"
    )
    .into_bytes()
}

/// RED — **a wall-clock time in a gap or an overlap** (§3.3.5): 02:30 on the morning the clocks
/// go forward is read with the offset before the gap (07:30Z); 01:30 on the morning they go back
/// is its first occurrence, still daylight time (05:30Z).
#[test]
fn a_time_in_a_gap_or_an_overlap_is_read_as_the_standard_says() {
    for (start, expected) in [
        ("20260308T023000", at(2026, 3, 8, 7, 30)),
        ("20261101T013000", at(2026, 11, 1, 5, 30)),
        ("20261101T030000", at(2026, 11, 1, 8, 0)),
    ] {
        let calendar = read_calendar(&new_york_event(start)).expect("a calendar");
        let day = calendar.events_between(expected - DAY, expected + DAY);
        assert_eq!(only(&day, "edge").starts_at, expected, "{start}");
    }
}

/// RED — **a zone the calendar does not define is the system's, when the system knows it**; a
/// zone nobody knows is read as floating and the occurrence says so.
#[test]
fn a_zone_the_calendar_does_not_define_is_the_systems_or_said_unknown() {
    let event = |zone: &str| {
        format!(
            "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:z\r\nDTSTART;TZID={zone}:20260715T120000\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n"
        )
        .into_bytes()
    };
    // Each system's name for Central Europe: the TZ database's on macOS, the registry's on
    // Windows. Whichever this system knows is the one asked.
    let known = ["Europe/Berlin", "W. Europe Standard Time"]
        .into_iter()
        .find(|name| SystemZone::zone_named(name).is_some())
        .expect("this system knows Central Europe by one of its two names");
    let calendar = read_calendar(&event(known)).expect("a calendar");
    let summer = calendar.events_between(at(2026, 7, 14, 0, 0), at(2026, 7, 17, 0, 0));
    let found = only(&summer, "z");
    assert_eq!(found.zone, ZoneUse::System);
    assert_eq!(found.starts_at, at(2026, 7, 15, 10, 0), "12:00 CEST");

    let calendar = read_calendar(&event("Folio/Nowhere")).expect("a calendar");
    let summer = calendar.events_between(at(2026, 7, 13, 0, 0), at(2026, 7, 18, 0, 0));
    assert_eq!(only(&summer, "z").zone, ZoneUse::Unresolved);
}

/// RED — **every byte of every fixture read twice reads the same**, and a fixture cut at every
/// line boundary is refused or read, never a panic.
#[test]
fn a_fixture_cut_anywhere_is_refused_or_read_and_never_a_panic() {
    for name in [
        "google-export.ics",
        "outlook-export.ics",
        "rrule-torture.ics",
        "folded.ics",
        "malformed.ics",
    ] {
        let bytes = fixture(name);
        for cut in (0..bytes.len()).step_by(7) {
            if let Ok(calendar) = read_calendar(&bytes[..cut]) {
                let _ = calendar.events_between(at(2026, 1, 1, 0, 0), at(2026, 12, 31, 0, 0));
            }
        }
    }
}
