//! **An iCalendar reader** (RFC 5545; 0.5.0 T-05-ICS-READER, plan ticket 16;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §6.1, revision (l)).
//!
//! What a calendar's ICS address serves — Google's *Secret address in iCal format*, a published
//! Outlook calendar, any feed — read into the events between two instants. Read-only: nothing
//! here writes a calendar. No window, no tool: the door that fetches a feed is
//! `calendar_connector`'s, and the tool that lists a range (`calendar_list`) is plan ticket 27's.
//!
//! # What it reads
//!
//! - **The lines**: folded lines joined (a line break followed by a space or a tab, CRLF or a
//!   bare LF) **as bytes, before any text is decoded**, so a publisher that folds a line in the
//!   middle of a UTF-8 character (RFC 5545 §3.1 names the case) reads back whole; a vCalendar
//!   1.0 property in `ENCODING=QUOTED-PRINTABLE` joined over its soft line breaks and decoded, in
//!   its `CHARSET` (UTF-8, ISO-8859-1, or GBK/GB2312/GB18030 through the system's decoder);
//!   parameter values quoted or not, with RFC 6868's `^n`, `^'` and `^^`; text values unescaped
//!   (`\\n`, `\\,`, `\\;`, `\\\\`).
//! - **The events**: `VEVENT`'s `UID`, `SUMMARY`, `LOCATION`, `DESCRIPTION`, `STATUS`,
//!   `DTSTART`, and `DTEND` or `DURATION` (neither: a day for a date, no length for a time);
//!   times as a `DATE` (an all-day event), a UTC `DATE-TIME`, one with a `TZID`, or a *floating*
//!   one with neither.
//! - **Recurrence**: `RRULE` with every `FREQ` and every part RFC 5545 §3.3.10 defines
//!   (`INTERVAL`, `COUNT`, `UNTIL`, `BYMONTH`, `BYWEEKNO`, `BYYEARDAY`, `BYMONTHDAY`, `BYDAY` with
//!   or without an ordinal, `BYHOUR`, `BYMINUTE`, `BYSECOND`, `BYSETPOS`, `WKST`), expanded in
//!   the wall-clock time of `DTSTART`'s zone; `RDATE` (dates, times and periods); `EXDATE`;
//!   `DTSTART` counted as the first occurrence (§3.8.5.3); `RECURRENCE-ID` overrides, with
//!   `RANGE=THISANDFUTURE`; an override or an event `STATUS:CANCELLED` is no occurrence.
//! - **Time zones**: a `TZID` is converted by the calendar's own `VTIMEZONE` (its `STANDARD`
//!   and `DAYLIGHT` observances, their `RRULE`s and `RDATE`s); a `TZID` the calendar does not
//!   define, and a floating time, by the system's zone data (`bt_platform::system_zones`: a
//!   named zone, or the machine's own for a floating time). A local time in a gap is read with
//!   the offset before the gap, and one in an overlap is its first occurrence (§3.3.5).
//!
//! # What bounds it
//!
//! - [`FEED_CEILING`] bytes before any parsing; [`LINE_CEILING`] for one unfolded line;
//!   [`COMPONENT_CEILING`] components and [`NESTING_CEILING`] levels.
//! - **A recurrence is expanded inside the asked window and nowhere else**: a rule without a
//!   `COUNT` starts at the period before the window, never at its `DTSTART`; every rule walks at
//!   most [`PERIOD_CEILING`] periods; the window is at most [`WINDOW_CEILING`] wide; one answer
//!   holds at most [`OCCURRENCE_CEILING`] occurrences. A bound reached is said
//!   ([`EventsBetween::cut`]), never silent.
//!
//! What it cannot read is counted, not guessed: an event with no `DTSTART` or with a value that
//! does not parse is left out and counted ([`IcsCalendar::unread`]); a zone nobody knows is
//! read as floating and the occurrence says so ([`ZoneUse::Unresolved`]).
#![allow(
    dead_code,
    reason = "T-05-CONNECTOR-TOOLS until 2027-01-31: the calendar tool (0.5.0 plan ticket 27, `calendar_list`) is the first reader of an occurrence's fields and of the window's cut"
)]

use std::cell::RefCell;
use std::collections::BTreeMap;

use bt_platform::system_zones::SystemZone;

use crate::seed::{civil_from_days, days_from_civil};

/// The most bytes a feed may have before it is parsed: a calendar of several thousand events is
/// well under it.
pub(crate) const FEED_CEILING: usize = 8 * 1024 * 1024;
/// The most bytes one content line may have once its folds are joined.
pub(crate) const LINE_CEILING: usize = 1024 * 1024;
/// The most components (events, zones, alarms, …) one feed may hold.
pub(crate) const COMPONENT_CEILING: usize = 50_000;
/// The deepest components may nest (`VCALENDAR` › `VEVENT` › `VALARM` is three).
pub(crate) const NESTING_CEILING: usize = 8;
/// The widest window one answer covers: a year and a day, in seconds.
pub(crate) const WINDOW_CEILING: i64 = 367 * DAY;
/// The most occurrences one answer holds.
pub(crate) const OCCURRENCE_CEILING: usize = 5_000;
/// The most periods (years, months, weeks, days, hours, …) one rule walks for one answer.
pub(crate) const PERIOD_CEILING: u64 = 200_000;
/// The most periods every rule of one answer walks, all told.
pub(crate) const ANSWER_PERIOD_CEILING: u64 = 2_000_000;
/// The largest `INTERVAL` a rule may name: a rule past it is an event left unread, never an
/// arithmetic that overflows.
pub(crate) const INTERVAL_CEILING: i64 = 1_000_000;

/// **The candidate starts one rule's expansion may make**, all its periods told: the work a
/// rule is allowed before it is cut, whatever its `BY` lists multiply to. A period whose
/// candidates would pass what is left is not built (0.5.0 T-05-ICS-READER review, P1).
pub(crate) const CANDIDATE_CEILING: u64 = 1_000_000;

/// Seconds in a day.
const DAY: i64 = 86_400;

// ── the calendar of days ────────────────────────────────────────────────────────────────────

/// The weekday of a day count, Monday 0 to Sunday 6 (1970-01-01 was a Thursday).
fn weekday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

fn days_in_year(year: i64) -> i64 {
    if is_leap(year) { 366 } else { 365 }
}

/// **A calendar date**, as an all-day occurrence names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CivilDate {
    /// The year.
    pub year: i64,
    /// 1–12.
    pub month: u8,
    /// 1–31.
    pub day: u8,
}

impl CivilDate {
    fn of_days(days: i64) -> Self {
        let (year, month, day) = civil_from_days(days);
        Self {
            year,
            month: u8::try_from(month).unwrap_or(1),
            day: u8::try_from(day).unwrap_or(1),
        }
    }
}

// ── the lines ───────────────────────────────────────────────────────────────────────────────

/// **Why a feed is not read as a calendar.** Folio's own words, never the feed's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum IcsRefusal {
    /// The feed is longer than [`FEED_CEILING`].
    TooLarge,
    /// One unfolded line is longer than [`LINE_CEILING`].
    LineTooLong,
    /// More components than [`COMPONENT_CEILING`], or deeper than [`NESTING_CEILING`].
    TooManyComponents,
    /// The feed does not begin a `VCALENDAR`: a sign-in page, an error page, another format.
    NotACalendar,
    /// A component is not closed, or closed by another's name, or a line is not a content line.
    Malformed,
}

/// The joined lines of a feed, as bytes: every fold removed, the vCalendar 1.0
/// quoted-printable soft line breaks joined.
fn unfold(bytes: &[u8]) -> Result<Vec<Vec<u8>>, IcsRefusal> {
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let mut lines: Vec<Vec<u8>> = Vec::new();
    let mut soft_break = false;
    for physical in bytes.split(|byte| *byte == b'\n') {
        let physical = physical.strip_suffix(b"\r").unwrap_or(physical);
        let folded = matches!(physical.first(), Some(b' ' | b'\t'));
        match lines.last_mut() {
            Some(last) if folded => last.extend_from_slice(&physical[1..]),
            Some(last) if soft_break => {
                // The `=` that ended the line was the soft break, not a byte of the value.
                last.pop();
                last.extend_from_slice(physical);
            }
            _ => lines.push(physical.to_vec()),
        }
        let Some(last) = lines.last() else { continue };
        if last.len() > LINE_CEILING {
            return Err(IcsRefusal::LineTooLong);
        }
        soft_break = last.ends_with(b"=") && is_quoted_printable(last);
    }
    lines.retain(|line| !line.is_empty());
    Ok(lines)
}

/// Whether a line's parameters (before its first `:` outside quotes) say quoted-printable.
fn is_quoted_printable(line: &[u8]) -> bool {
    let mut quoted = false;
    let head_end = line
        .iter()
        .position(|byte| {
            if *byte == b'"' {
                quoted = !quoted;
            }
            *byte == b':' && !quoted
        })
        .unwrap_or(line.len());
    line[..head_end]
        .to_ascii_uppercase()
        .windows(b"QUOTED-PRINTABLE".len())
        .any(|window| window == b"QUOTED-PRINTABLE")
}

/// **One content line**: its name (upper case), its parameters (names upper case, values as
/// written once RFC 6868 is undone), and its value (raw, not yet unescaped or decoded).
#[derive(Clone, Debug)]
struct ContentLine {
    name: String,
    params: Vec<(String, Vec<String>)>,
    value: String,
}

impl ContentLine {
    fn param(&self, name: &str) -> Option<&str> {
        self.params
            .iter()
            .find(|(key, _)| key == name)
            .and_then(|(_, values)| values.first())
            .map(String::as_str)
    }
}

/// RFC 6868's parameter-value escapes: `^n` a line break, `^'` a quote, `^^` a caret.
fn caret_decoded(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(glyph) = chars.next() {
        if glyph == '^' {
            match chars.peek() {
                Some('n' | 'N') => {
                    chars.next();
                    out.push('\n');
                    continue;
                }
                Some('\'') => {
                    chars.next();
                    out.push('"');
                    continue;
                }
                Some('^') => {
                    chars.next();
                    out.push('^');
                    continue;
                }
                _ => {}
            }
        }
        out.push(glyph);
    }
    out
}

/// A content line split into its name, parameters and value; `None` for a line that is not one.
fn content_line(text: &str) -> Option<ContentLine> {
    let mut chars = text.char_indices().peekable();
    let mut name_end = text.len();
    while let Some(&(index, glyph)) = chars.peek() {
        if glyph == ';' || glyph == ':' {
            name_end = index;
            break;
        }
        chars.next();
    }
    let name = text[..name_end].trim();
    if name.is_empty()
        || !name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return None;
    }
    let mut params = Vec::new();
    let mut rest = &text[name_end..];
    loop {
        let separator = rest.chars().next()?;
        rest = &rest[1..];
        if separator == ':' {
            break;
        }
        // A parameter: NAME=value[,value]…
        let equals = rest.find('=')?;
        let key = rest[..equals].trim().to_ascii_uppercase();
        rest = &rest[equals + 1..];
        let mut values = Vec::new();
        loop {
            let (value, after) = if let Some(quoted) = rest.strip_prefix('"') {
                let close = quoted.find('"')?;
                (&quoted[..close], &quoted[close + 1..])
            } else {
                let end = rest.find([',', ';', ':']).unwrap_or(rest.len());
                (&rest[..end], &rest[end..])
            };
            values.push(caret_decoded(value));
            rest = after;
            if let Some(more) = rest.strip_prefix(',') {
                rest = more;
                continue;
            }
            break;
        }
        params.push((key, values));
    }
    Some(ContentLine {
        name: name.to_ascii_uppercase(),
        params,
        value: rest.to_owned(),
    })
}

/// **A component**: its name, its own properties, and the components inside it.
#[derive(Clone, Debug, Default)]
struct IcsComponent {
    name: String,
    properties: Vec<ContentLine>,
    children: Vec<IcsComponent>,
}

impl IcsComponent {
    fn first_line(&self, name: &str) -> Option<&ContentLine> {
        self.properties
            .iter()
            .find(|property| property.name == name)
    }

    fn lines_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a ContentLine> + 'a {
        self.properties
            .iter()
            .filter(move |property| property.name == name)
    }
}

/// The feed's top-level `VCALENDAR` components; their lines decoded as text (lossily where a
/// line is not UTF-8, which the answer says).
fn components(bytes: &[u8]) -> Result<(Vec<IcsComponent>, bool), IcsRefusal> {
    if bytes.len() > FEED_CEILING {
        return Err(IcsRefusal::TooLarge);
    }
    let lines = unfold(bytes)?;
    let mut lossy = false;
    let mut stack: Vec<IcsComponent> = Vec::new();
    let mut calendars = Vec::new();
    let mut count = 0usize;
    for line in lines {
        let text = match String::from_utf8(line) {
            Ok(text) => text,
            Err(error) => {
                lossy = true;
                String::from_utf8_lossy(error.as_bytes()).into_owned()
            }
        };
        let Some(property) = content_line(&text) else {
            if stack.is_empty() && calendars.is_empty() {
                return Err(IcsRefusal::NotACalendar);
            }
            return Err(IcsRefusal::Malformed);
        };
        match property.name.as_str() {
            "BEGIN" => {
                let name = property.value.trim().to_ascii_uppercase();
                if stack.is_empty() && name != "VCALENDAR" {
                    return Err(IcsRefusal::NotACalendar);
                }
                count += 1;
                if count > COMPONENT_CEILING || stack.len() >= NESTING_CEILING {
                    return Err(IcsRefusal::TooManyComponents);
                }
                stack.push(IcsComponent {
                    name,
                    ..IcsComponent::default()
                });
            }
            "END" => {
                let name = property.value.trim().to_ascii_uppercase();
                let Some(done) = stack.pop() else {
                    return Err(IcsRefusal::Malformed);
                };
                if done.name != name {
                    return Err(IcsRefusal::Malformed);
                }
                match stack.last_mut() {
                    Some(parent) => parent.children.push(done),
                    None => calendars.push(done),
                }
            }
            _ => match stack.last_mut() {
                Some(open) => open.properties.push(property),
                None if calendars.is_empty() => return Err(IcsRefusal::NotACalendar),
                // Text after the last `END:VCALENDAR` is no part of the calendar.
                None => {}
            },
        }
    }
    if !stack.is_empty() {
        return Err(IcsRefusal::Malformed);
    }
    if calendars.is_empty() {
        return Err(IcsRefusal::NotACalendar);
    }
    Ok((calendars, lossy))
}

// ── values ──────────────────────────────────────────────────────────────────────────────────

/// RFC 5545 §3.3.11's text: `\\n` and `\\N` a line break, `\\,` `\\;` `\\\\` the character.
fn unescaped_text(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(glyph) = chars.next() {
        if glyph != '\\' {
            out.push(glyph);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

/// Quoted-printable's bytes: `=XX` a byte, `=` at the end of a line already joined.
fn quoted_printable_bytes(value: &str) -> Vec<u8> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'=' {
            let hex = bytes.get(index + 1..index + 3).and_then(|pair| {
                std::str::from_utf8(pair)
                    .ok()
                    .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            });
            if let Some(byte) = hex {
                out.push(byte);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    out
}

/// A property's text: decoded from quoted-printable in its charset when it says so, then
/// unescaped. Answers whether the decoding had to substitute.
fn property_text(property: &ContentLine) -> (String, bool) {
    let quoted_printable = property
        .param("ENCODING")
        .is_some_and(|encoding| encoding.eq_ignore_ascii_case("QUOTED-PRINTABLE"));
    if !quoted_printable {
        return (unescaped_text(&property.value), false);
    }
    let bytes = quoted_printable_bytes(&property.value);
    let charset = property
        .param("CHARSET")
        .unwrap_or("UTF-8")
        .to_ascii_uppercase();
    let (text, lossy) = match charset.as_str() {
        "ISO-8859-1" | "LATIN1" | "US-ASCII" => {
            (bytes.iter().map(|byte| char::from(*byte)).collect(), false)
        }
        "GBK" | "GB2312" | "GB18030" => match bt_platform::legacy_charsets::decode_gbk(&bytes) {
            Some(text) => (text, false),
            None => (String::from_utf8_lossy(&bytes).into_owned(), true),
        },
        _ => match String::from_utf8(bytes) {
            Ok(text) => (text, false),
            Err(error) => (String::from_utf8_lossy(error.as_bytes()).into_owned(), true),
        },
    };
    (unescaped_text(&text), lossy)
}

/// **A time as a calendar states it.**
#[derive(Clone, Debug, PartialEq, Eq)]
enum IcsTime {
    /// A date: days from 1970-01-01.
    Date(i64),
    /// An instant: seconds from 1970-01-01T00:00:00Z.
    Utc(i64),
    /// A wall-clock time, as seconds counted as if it were UTC, in the named zone or, with
    /// none, floating.
    Local { seconds: i64, zone: Option<String> },
}

/// `YYYYMMDD`, days from 1970-01-01.
fn parse_date(text: &str) -> Option<i64> {
    if text.len() != 8 || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let year: i64 = text[0..4].parse().ok()?;
    let month: i64 = text[4..6].parse().ok()?;
    let day: i64 = text[6..8].parse().ok()?;
    ((1..=12).contains(&month) && (1..=days_in_month(year, month)).contains(&day))
        .then(|| days_from_civil(year, month, day))
}

/// `YYYYMMDDTHHMMSS[Z]`: seconds counted as if UTC, and whether it said `Z`.
fn parse_date_time(text: &str) -> Option<(i64, bool)> {
    let (date, time) = text.split_once(['T', 't'])?;
    let days = parse_date(date)?;
    let (time, utc) = match time.strip_suffix(['Z', 'z']) {
        Some(time) => (time, true),
        None => (time, false),
    };
    if time.len() != 6 || !time.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let hour: i64 = time[0..2].parse().ok()?;
    let minute: i64 = time[2..4].parse().ok()?;
    // 60 is a leap second; it is read as the second before it.
    let second: i64 = time[4..6].parse::<i64>().ok()?.min(59);
    (hour < 24 && minute < 60).then_some((days * DAY + hour * 3600 + minute * 60 + second, utc))
}

/// The zone a `TZID` names, with a global id's leading `/` taken off.
fn tzid_of(property: &ContentLine) -> Option<String> {
    property
        .param("TZID")
        .map(|zone| zone.trim().trim_start_matches('/').to_owned())
        .filter(|zone| !zone.is_empty())
}

/// One value of a date or date-time property, in the property's `VALUE` and `TZID`.
fn time_value(text: &str, property: &ContentLine) -> Option<IcsTime> {
    let text = text.trim();
    let is_date = property
        .param("VALUE")
        .is_some_and(|value| value.eq_ignore_ascii_case("DATE"))
        || (text.len() == 8 && !text.contains(['T', 't']));
    if is_date {
        return parse_date(text).map(IcsTime::Date);
    }
    let (seconds, utc) = parse_date_time(text)?;
    Some(if utc {
        IcsTime::Utc(seconds)
    } else {
        IcsTime::Local {
            seconds,
            zone: tzid_of(property),
        }
    })
}

/// Every value of a property that may hold several (`EXDATE`, `RDATE`).
fn time_values(property: &ContentLine) -> Option<Vec<IcsTime>> {
    property
        .value
        .split(',')
        .filter(|text| !text.trim().is_empty())
        .map(|text| time_value(text, property))
        .collect()
}

/// **A duration** (§3.3.6): nominal days (and weeks) and exact seconds, with its sign.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct IcsDuration {
    days: i64,
    seconds: i64,
}

fn parse_duration(text: &str) -> Option<IcsDuration> {
    let text = text.trim();
    let (sign, text) = match text.as_bytes().first()? {
        b'-' => (-1, &text[1..]),
        b'+' => (1, &text[1..]),
        _ => (1, text),
    };
    let text = text.strip_prefix(['P', 'p'])?;
    let (mut days, mut seconds) = (0i64, 0i64);
    let mut number = String::new();
    let mut in_time = false;
    let mut any = false;
    for glyph in text.chars() {
        match glyph.to_ascii_uppercase() {
            digit if digit.is_ascii_digit() => number.push(digit),
            'T' if number.is_empty() => in_time = true,
            unit => {
                let value: i64 = number.parse().ok()?;
                number.clear();
                any = true;
                match (unit, in_time) {
                    ('W', false) => days = days.checked_add(value.checked_mul(7)?)?,
                    ('D', false) => days = days.checked_add(value)?,
                    ('H', true) => seconds = seconds.checked_add(value.checked_mul(3600)?)?,
                    ('M', true) => seconds = seconds.checked_add(value.checked_mul(60)?)?,
                    ('S', true) => seconds = seconds.checked_add(value)?,
                    _ => return None,
                }
            }
        }
    }
    (any && number.is_empty()).then_some(IcsDuration {
        days: sign * days,
        seconds: sign * seconds,
    })
}

// ── recurrence rules ────────────────────────────────────────────────────────────────────────

/// A rule's frequency, finest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Frequency {
    Secondly,
    Minutely,
    Hourly,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// **A recurrence rule** (§3.3.10), every part it defines.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RecurrenceRule {
    frequency: Frequency,
    interval: i64,
    count: Option<u64>,
    until: Option<IcsTime>,
    by_second: Vec<i64>,
    by_minute: Vec<i64>,
    by_hour: Vec<i64>,
    /// Weekdays (Monday 0), each with its ordinal when it has one.
    by_day: Vec<(Option<i64>, i64)>,
    by_month_day: Vec<i64>,
    by_year_day: Vec<i64>,
    by_week_no: Vec<i64>,
    by_month: Vec<i64>,
    by_set_pos: Vec<i64>,
    week_start: i64,
}

fn weekday_of(text: &str) -> Option<i64> {
    Some(match text.to_ascii_uppercase().as_str() {
        "MO" => 0,
        "TU" => 1,
        "WE" => 2,
        "TH" => 3,
        "FR" => 4,
        "SA" => 5,
        "SU" => 6,
        _ => return None,
    })
}

/// A list of integers, each inside `range` once its sign is taken off, zero never.
fn integers(text: &str, range: std::ops::RangeInclusive<i64>) -> Option<Vec<i64>> {
    text.split(',')
        .map(|item| {
            let value: i64 = item.trim().parse().ok()?;
            (value != 0 && range.contains(&value.abs())).then_some(value)
        })
        .collect()
}

/// Seconds, minutes, hours: never negative, zero allowed.
fn clock_values(text: &str, highest: i64) -> Option<Vec<i64>> {
    text.split(',')
        .map(|item| {
            let value: i64 = item.trim().parse().ok()?;
            (0..=highest).contains(&value).then_some(value)
        })
        .collect()
}

fn parse_rule(property: &ContentLine) -> Option<RecurrenceRule> {
    let mut rule = RecurrenceRule {
        frequency: Frequency::Daily,
        interval: 1,
        count: None,
        until: None,
        by_second: Vec::new(),
        by_minute: Vec::new(),
        by_hour: Vec::new(),
        by_day: Vec::new(),
        by_month_day: Vec::new(),
        by_year_day: Vec::new(),
        by_week_no: Vec::new(),
        by_month: Vec::new(),
        by_set_pos: Vec::new(),
        week_start: 0,
    };
    let mut frequency = None;
    for part in property.value.split(';').filter(|part| !part.is_empty()) {
        let (key, value) = part.split_once('=')?;
        match key.trim().to_ascii_uppercase().as_str() {
            "FREQ" => {
                frequency = Some(match value.trim().to_ascii_uppercase().as_str() {
                    "SECONDLY" => Frequency::Secondly,
                    "MINUTELY" => Frequency::Minutely,
                    "HOURLY" => Frequency::Hourly,
                    "DAILY" => Frequency::Daily,
                    "WEEKLY" => Frequency::Weekly,
                    "MONTHLY" => Frequency::Monthly,
                    "YEARLY" => Frequency::Yearly,
                    _ => return None,
                });
            }
            "INTERVAL" => {
                rule.interval = value
                    .trim()
                    .parse()
                    .ok()
                    .filter(|n: &i64| (1..=INTERVAL_CEILING).contains(n))?;
            }
            "COUNT" => rule.count = Some(value.trim().parse().ok()?),
            "UNTIL" => {
                let text = value.trim();
                rule.until = Some(match parse_date_time(text) {
                    Some((seconds, true)) => IcsTime::Utc(seconds),
                    Some((seconds, false)) => IcsTime::Local {
                        seconds,
                        zone: None,
                    },
                    None => IcsTime::Date(parse_date(text)?),
                });
            }
            "BYSECOND" => rule.by_second = clock_values(value, 60)?,
            "BYMINUTE" => rule.by_minute = clock_values(value, 59)?,
            "BYHOUR" => rule.by_hour = clock_values(value, 23)?,
            "BYDAY" => {
                rule.by_day = value
                    .split(',')
                    .map(|item| {
                        let item = item.trim();
                        let split = item.len().checked_sub(2)?;
                        let day = weekday_of(item.get(split..)?)?;
                        let ordinal = &item[..split];
                        if ordinal.is_empty() {
                            return Some((None, day));
                        }
                        let ordinal: i64 = ordinal.parse().ok()?;
                        (ordinal != 0 && ordinal.abs() <= 53).then_some((Some(ordinal), day))
                    })
                    .collect::<Option<_>>()?;
            }
            "BYMONTHDAY" => rule.by_month_day = integers(value, 1..=31)?,
            "BYYEARDAY" => rule.by_year_day = integers(value, 1..=366)?,
            "BYWEEKNO" => rule.by_week_no = integers(value, 1..=53)?,
            "BYMONTH" => {
                rule.by_month = integers(value, 1..=12)?.into_iter().map(i64::abs).collect()
            }
            "BYSETPOS" => rule.by_set_pos = integers(value, 1..=366)?,
            "WKST" => rule.week_start = weekday_of(value.trim())?,
            // An extension part (`X-…`, RSCALE, …) changes nothing this reader does.
            _ => {}
        }
    }
    rule.frequency = frequency?;
    // Each list once and in order: a value named twice is one value (§3.3.10 sets), and the
    // periods' candidates are then made in time order. `BYSECOND=60` (a leap second) is the
    // minute's last second, as everywhere else in this reader.
    for second in &mut rule.by_second {
        *second = (*second).min(59);
    }
    for list in [
        &mut rule.by_second,
        &mut rule.by_minute,
        &mut rule.by_hour,
        &mut rule.by_month_day,
        &mut rule.by_year_day,
        &mut rule.by_week_no,
        &mut rule.by_month,
        &mut rule.by_set_pos,
    ] {
        list.sort_unstable();
        list.dedup();
    }
    rule.by_day.sort_unstable();
    rule.by_day.dedup();
    Some(rule)
}

/// **The clock a rule's candidates are wall-clock times on**: where the rule ends, and which
/// wall-clock times exist there.
trait RuleClock {
    /// Whether the candidate at `local` seconds is past the rule's `UNTIL`.
    fn is_past(&self, local: i64) -> bool;
    /// Whether `local` names a time on this clock: not in the hour a zone skips when its clocks
    /// go forward. A candidate that does not is no occurrence and is not counted (§3.3.10:
    /// "nonexistent local time … MUST be ignored and MUST NOT be counted").
    fn exists(&self, local: i64) -> bool;
}

/// **What one expansion found**: the starts, in wall-clock seconds, and the periods walked.
#[derive(Debug, Default)]
struct RuleStarts {
    starts: Vec<i64>,
    periods: u64,
    /// The rule walked [`PERIOD_CEILING`] periods, or would have made more than
    /// [`CANDIDATE_CEILING`] candidates, or kept more than [`OCCURRENCE_CEILING`] starts, and
    /// was stopped there.
    cut: bool,
}

/// The first day of the week (starting on `week_start`) that holds `days`.
fn week_start_of(days: i64, week_start: i64) -> i64 {
    days - (weekday(days) - week_start).rem_euclid(7)
}

/// The first day of week 1 of `year`: the week (starting on `week_start`) that holds at least
/// four of the year's days (§3.3.10, BYWEEKNO).
fn first_week_of(year: i64, week_start: i64) -> i64 {
    let first = days_from_civil(year, 1, 1);
    let into = (weekday(first) - week_start).rem_euclid(7);
    if into <= 3 {
        first - into
    } else {
        first + 7 - into
    }
}

impl RecurrenceRule {
    /// Days, hours, … are filled from the start when the rule names none of the finer parts
    /// (§3.3.10: "information … not specified … is derived from DTSTART").
    fn completed(&self, start: i64) -> Self {
        let mut rule = self.clone();
        let days = start.div_euclid(DAY);
        let (_, month, day) = civil_from_days(days);
        let of_day = start.rem_euclid(DAY);
        let names_a_day = !rule.by_week_no.is_empty()
            || !rule.by_year_day.is_empty()
            || !rule.by_month_day.is_empty()
            || !rule.by_day.is_empty();
        if !names_a_day {
            match rule.frequency {
                Frequency::Yearly => {
                    if rule.by_month.is_empty() {
                        rule.by_month = vec![month];
                    }
                    rule.by_month_day = vec![day];
                }
                Frequency::Monthly => rule.by_month_day = vec![day],
                Frequency::Weekly => rule.by_day = vec![(None, weekday(days))],
                _ => {}
            }
        }
        if rule.by_hour.is_empty() && rule.frequency > Frequency::Hourly {
            rule.by_hour = vec![of_day / 3600];
        }
        if rule.by_minute.is_empty() && rule.frequency > Frequency::Minutely {
            rule.by_minute = vec![of_day % 3600 / 60];
        }
        if rule.by_second.is_empty() && rule.frequency > Frequency::Secondly {
            rule.by_second = vec![of_day % 60];
        }
        rule
    }

    /// The days of period `index` (counted from the start's period), first to last, before
    /// the day parts limit them.
    fn period_days(&self, start: i64, index: i64) -> std::ops::Range<i64> {
        let days = start.div_euclid(DAY);
        let (year, month, _) = civil_from_days(days);
        let step = index * self.interval;
        match self.frequency {
            Frequency::Yearly => {
                let year = year + step;
                if self.by_week_no.is_empty() {
                    days_from_civil(year, 1, 1)..days_from_civil(year + 1, 1, 1)
                } else {
                    first_week_of(year, self.week_start)..first_week_of(year + 1, self.week_start)
                }
            }
            Frequency::Monthly => {
                let months = (year * 12 + month - 1) + step;
                let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
                let first = days_from_civil(year, month, 1);
                first..first + days_in_month(year, month)
            }
            Frequency::Weekly => {
                let first = week_start_of(days, self.week_start) + 7 * step;
                first..first + 7
            }
            Frequency::Daily => (days + step)..(days + step + 1),
            Frequency::Hourly | Frequency::Minutely | Frequency::Secondly => {
                let first = self.period_start(start, index).div_euclid(DAY);
                first..first + 1
            }
        }
    }

    /// The first second of period `index` for the finer frequencies (an hour, a minute, a
    /// second); for the others, the first second of its first day.
    fn period_start(&self, start: i64, index: i64) -> i64 {
        let step = index * self.interval;
        match self.frequency {
            Frequency::Hourly => start - start.rem_euclid(3600) + step * 3600,
            Frequency::Minutely => start - start.rem_euclid(60) + step * 60,
            Frequency::Secondly => start + step,
            _ => self.period_days(start, index).start * DAY,
        }
    }

    /// The period index at or before the one holding `local`, for a rule that may skip there.
    fn period_before(&self, start: i64, local: i64) -> i64 {
        if local <= start {
            return 0;
        }
        let units = match self.frequency {
            Frequency::Yearly => {
                let (from, _, _) = civil_from_days(start.div_euclid(DAY));
                let (to, _, _) = civil_from_days(local.div_euclid(DAY));
                to - from
            }
            Frequency::Monthly => {
                let (from_year, from_month, _) = civil_from_days(start.div_euclid(DAY));
                let (to_year, to_month, _) = civil_from_days(local.div_euclid(DAY));
                (to_year * 12 + to_month) - (from_year * 12 + from_month)
            }
            Frequency::Weekly => {
                (week_start_of(local.div_euclid(DAY), self.week_start)
                    - week_start_of(start.div_euclid(DAY), self.week_start))
                    / 7
            }
            Frequency::Daily => local.div_euclid(DAY) - start.div_euclid(DAY),
            Frequency::Hourly => (local - start).div_euclid(3600),
            Frequency::Minutely => (local - start).div_euclid(60),
            Frequency::Secondly => local - start,
        };
        (units.div_euclid(self.interval) - 1).max(0)
    }

    /// Whether `day` passes the day parts, in a period of this rule's frequency.
    fn keeps_day(&self, day: i64, period: &std::ops::Range<i64>) -> bool {
        let (year, month, month_day) = civil_from_days(day);
        if !self.by_month.is_empty() && !self.by_month.contains(&month) {
            return false;
        }
        if !self.by_week_no.is_empty() {
            let (first, next) = (period.start, period.end);
            let weeks = (next - first) / 7;
            let number = (day - first).div_euclid(7) + 1;
            if !self
                .by_week_no
                .iter()
                .any(|wanted| *wanted == number || weeks + 1 + *wanted == number)
            {
                return false;
            }
        }
        if !self.by_year_day.is_empty() {
            let of_year = day - days_from_civil(year, 1, 1) + 1;
            let length = days_in_year(year);
            if !self
                .by_year_day
                .iter()
                .any(|wanted| *wanted == of_year || length + 1 + *wanted == of_year)
            {
                return false;
            }
        }
        if !self.by_month_day.is_empty() {
            let length = days_in_month(year, month);
            if !self
                .by_month_day
                .iter()
                .any(|wanted| *wanted == month_day || length + 1 + *wanted == month_day)
            {
                return false;
            }
        }
        if !self.by_day.is_empty() {
            let day_of_week = weekday(day);
            // An ordinal counts within the month (MONTHLY, or YEARLY with BYMONTH) or the year
            // (YEARLY alone); in a finer frequency, or beside BYWEEKNO, it has no meaning and the
            // weekday is what is kept.
            let span = match self.frequency {
                Frequency::Monthly => Some(
                    days_from_civil(year, month, 1)
                        ..days_from_civil(year, month, 1) + days_in_month(year, month),
                ),
                Frequency::Yearly if self.by_week_no.is_empty() => {
                    Some(if self.by_month.is_empty() {
                        days_from_civil(year, 1, 1)..days_from_civil(year + 1, 1, 1)
                    } else {
                        days_from_civil(year, month, 1)
                            ..days_from_civil(year, month, 1) + days_in_month(year, month)
                    })
                }
                _ => None,
            };
            let kept = self.by_day.iter().any(|(ordinal, wanted)| {
                if *wanted != day_of_week {
                    return false;
                }
                match (ordinal, &span) {
                    (Some(ordinal), Some(span)) => {
                        let first = span.start + (wanted - weekday(span.start)).rem_euclid(7);
                        let from_start = (day - first) / 7 + 1;
                        let last = span.end - 1 - (weekday(span.end - 1) - wanted).rem_euclid(7);
                        let from_end = -((last - day) / 7 + 1);
                        *ordinal == from_start || *ordinal == from_end
                    }
                    _ => true,
                }
            });
            if !kept {
                return false;
            }
        }
        true
    }

    /// **The starts of period `index`, sorted, after `BYSETPOS`** — or `None` when making them
    /// would pass the `work` left (each candidate is one unit, counted before any is made, so a
    /// rule whose lists multiply past the budget costs nothing but the count).
    fn period_starts(&self, start: i64, index: i64, work: &mut u64) -> Option<Vec<i64>> {
        let period = self.period_days(start, index);
        let first_second = self.period_start(start, index);
        // The clock parts are the period's own (a finer frequency's one hour, minute or second)
        // or the rule's lists, the same for every day of the period.
        let hours: &[i64] = &if self.frequency <= Frequency::Hourly {
            let hour = first_second.rem_euclid(DAY) / 3600;
            if self.by_hour.is_empty() || self.by_hour.contains(&hour) {
                vec![hour]
            } else {
                Vec::new()
            }
        } else {
            self.by_hour.clone()
        };
        let minutes: &[i64] = &if self.frequency <= Frequency::Minutely {
            let minute = first_second.rem_euclid(3600) / 60;
            if self.by_minute.is_empty() || self.by_minute.contains(&minute) {
                vec![minute]
            } else {
                Vec::new()
            }
        } else {
            self.by_minute.clone()
        };
        let seconds: &[i64] = &if self.frequency == Frequency::Secondly {
            let second = first_second.rem_euclid(60);
            if self.by_second.is_empty() || self.by_second.contains(&second) {
                vec![second]
            } else {
                Vec::new()
            }
        } else {
            self.by_second.clone()
        };
        let days: Vec<i64> = period
            .clone()
            .filter(|day| self.keeps_day(*day, &period))
            .collect();
        let candidates = [days.len(), hours.len(), minutes.len(), seconds.len()]
            .into_iter()
            .try_fold(1_u64, |product, length| {
                product.checked_mul(u64::try_from(length).ok()?)
            })
            .unwrap_or(u64::MAX)
            .max(1);
        *work = work.checked_sub(candidates)?;
        // Days, hours, minutes and seconds each in order and each once: the candidates are made
        // in time order, with no repeat.
        let mut found = Vec::with_capacity(usize::try_from(candidates).unwrap_or(0));
        for day in &days {
            for hour in hours {
                for minute in minutes {
                    for second in seconds {
                        found.push(day * DAY + hour * 3600 + minute * 60 + second);
                    }
                }
            }
        }
        if self.by_set_pos.is_empty() {
            return Some(found);
        }
        let length = i64::try_from(found.len()).unwrap_or(i64::MAX);
        let mut chosen: Vec<i64> = self
            .by_set_pos
            .iter()
            .filter_map(|position| {
                let index = if *position > 0 {
                    position - 1
                } else {
                    length + position
                };
                usize::try_from(index)
                    .ok()
                    .and_then(|index| found.get(index).copied())
            })
            .collect();
        chosen.sort_unstable();
        chosen.dedup();
        Some(chosen)
    }

    /// **The rule's starts, in wall-clock seconds, from `start` (always the first, §3.8.5.3)
    /// up to `last` inclusive**, the earliest kept at or after `first` — unless the rule counts
    /// (`COUNT`), when every start from `start` is walked so the count is right. A candidate
    /// the `clock` does not have is skipped and not counted. Bounded by [`PERIOD_CEILING`]
    /// periods, [`CANDIDATE_CEILING`] candidates and [`OCCURRENCE_CEILING`] starts kept.
    fn expand_starts(
        &self,
        start: i64,
        first: i64,
        last: i64,
        clock: &dyn RuleClock,
    ) -> RuleStarts {
        let rule = self.completed(start);
        let mut expanded = RuleStarts::default();
        let mut work = CANDIDATE_CEILING;
        let mut taken: u64 = 1;
        if start >= first && start <= last {
            expanded.starts.push(start);
        }
        if self.count == Some(1) || self.count == Some(0) {
            return expanded;
        }
        let mut index = if self.count.is_some() {
            0
        } else {
            rule.period_before(start, first)
        };
        loop {
            if expanded.periods >= PERIOD_CEILING {
                expanded.cut = true;
                return expanded;
            }
            expanded.periods += 1;
            if rule.period_start(start, index) > last {
                return expanded;
            }
            let Some(candidates) = rule.period_starts(start, index, &mut work) else {
                expanded.cut = true;
                return expanded;
            };
            for candidate in candidates {
                if candidate <= start {
                    continue;
                }
                if candidate > last || clock.is_past(candidate) {
                    return expanded;
                }
                if !clock.exists(candidate) {
                    continue;
                }
                taken += 1;
                if candidate >= first {
                    if expanded.starts.len() > OCCURRENCE_CEILING {
                        expanded.cut = true;
                        return expanded;
                    }
                    expanded.starts.push(candidate);
                }
                if self.count.is_some_and(|count| taken >= count) {
                    return expanded;
                }
            }
            index += 1;
        }
    }
}

// ── zones ───────────────────────────────────────────────────────────────────────────────────

/// One observance of a `VTIMEZONE`: where it begins, the offsets either side, and its rules.
#[derive(Clone, Debug)]
struct Observance {
    start: i64,
    from: i32,
    to: i32,
    rules: Vec<RecurrenceRule>,
    dates: Vec<i64>,
}

/// **A `VTIMEZONE`'s rules.**
#[derive(Clone, Debug, Default)]
pub(crate) struct ZoneRules {
    observances: Vec<Observance>,
}

/// `±HHMM[SS]`, seconds east.
fn parse_offset(text: &str) -> Option<i32> {
    let text = text.trim();
    let (sign, digits) = match text.as_bytes().first()? {
        b'+' => (1, &text[1..]),
        b'-' => (-1, &text[1..]),
        _ => return None,
    };
    if !(digits.len() == 4 || digits.len() == 6) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let hours: i32 = digits[0..2].parse().ok()?;
    let minutes: i32 = digits[2..4].parse().ok()?;
    let seconds: i32 = digits.get(4..6).map_or(Some(0), |s| s.parse().ok())?;
    Some(sign * (hours * 3600 + minutes * 60 + seconds))
}

/// **An observance's clock**: its onsets are wall-clock times in the offset before them
/// (`TZOFFSETFROM`), a fixed offset in which every time exists; its rules end at their `UNTIL`,
/// written in UTC.
struct ObservanceClock<'a> {
    until: Option<&'a IcsTime>,
    from: i32,
}

impl ObservanceClock<'_> {
    /// The last wall-clock second the rule's `UNTIL` allows, if it has one.
    fn until_local(&self) -> Option<i64> {
        Some(match self.until? {
            IcsTime::Utc(until) => until + i64::from(self.from),
            IcsTime::Local { seconds, .. } => *seconds,
            IcsTime::Date(days) => days * DAY + DAY - 1,
        })
    }
}

impl RuleClock for ObservanceClock<'_> {
    fn is_past(&self, local: i64) -> bool {
        self.until_local().is_some_and(|until| local > until)
    }

    fn exists(&self, _local: i64) -> bool {
        true
    }
}

/// How far back one look for an observance's latest onset reaches, at first; each look that
/// finds none looks twice as far.
const ONSET_LOOK: i64 = 2 * 366 * DAY;

impl ZoneRules {
    fn from_vtimezone(component: &IcsComponent) -> Option<Self> {
        let observances: Vec<Observance> = component
            .children
            .iter()
            .filter(|child| child.name == "STANDARD" || child.name == "DAYLIGHT")
            .filter_map(|child| {
                let start = match time_value(
                    &child.first_line("DTSTART")?.value,
                    child.first_line("DTSTART")?,
                )? {
                    IcsTime::Local { seconds, .. } | IcsTime::Utc(seconds) => seconds,
                    IcsTime::Date(days) => days * DAY,
                };
                Some(Observance {
                    start,
                    from: parse_offset(&child.first_line("TZOFFSETFROM")?.value)?,
                    to: parse_offset(&child.first_line("TZOFFSETTO")?.value)?,
                    rules: child.lines_named("RRULE").filter_map(parse_rule).collect(),
                    dates: child
                        .lines_named("RDATE")
                        .filter_map(time_values)
                        .flatten()
                        .map(|time| match time {
                            IcsTime::Local { seconds, .. } | IcsTime::Utc(seconds) => seconds,
                            IcsTime::Date(days) => days * DAY,
                        })
                        .collect(),
                })
            })
            .collect();
        (!observances.is_empty()).then_some(Self { observances })
    }

    /// **The latest onset of `rule` at or before wall-clock `bound`** (in the observance's
    /// offset before it), wherever it is: in the years just before `bound`, or at the rule's
    /// last onset when its `UNTIL` or `COUNT` ended it long before (§3.6.5: a rule that has
    /// ended still placed its last transition, which holds until another observance's).
    fn latest_onset(observance: &Observance, rule: &RecurrenceRule, bound: i64) -> Option<i64> {
        let clock = ObservanceClock {
            until: rule.until.as_ref(),
            from: observance.from,
        };
        let mut high = clock.until_local().map_or(bound, |until| until.min(bound));
        let mut look = ONSET_LOOK;
        while high >= observance.start {
            let low = high.saturating_sub(look).max(observance.start);
            let found = rule.expand_starts(observance.start, low, high, &clock);
            if let Some(latest) = found.starts.last() {
                return Some(*latest);
            }
            if low <= observance.start || found.cut {
                return None;
            }
            high = low - 1;
            look = look.saturating_mul(2);
        }
        None
    }

    /// The offset in force at the instant `utc`: the latest onset at or before it, or, before
    /// every onset, the earliest observance's offset before its own.
    fn zone_offset_at(&self, utc: i64) -> i32 {
        let mut latest: Option<(i64, i32)> = None;
        let mut earliest: Option<(i64, i32)> = None;
        for observance in &self.observances {
            // An onset's wall-clock time is stated in the offset before it.
            let local_bound = utc + i64::from(observance.from);
            let mut onsets: Vec<i64> = std::iter::once(observance.start)
                .chain(observance.dates.iter().copied())
                .collect();
            for rule in &observance.rules {
                onsets.extend(Self::latest_onset(observance, rule, local_bound));
            }
            for onset in onsets {
                let onset_utc = onset - i64::from(observance.from);
                if earliest.is_none_or(|(at, _)| onset_utc < at) {
                    earliest = Some((onset_utc, observance.from));
                }
                if onset_utc <= utc && latest.is_none_or(|(at, _)| onset_utc > at) {
                    latest = Some((onset_utc, observance.to));
                }
            }
        }
        latest.or(earliest).map_or(0, |(_, offset)| offset)
    }
}

/// **How an occurrence's times were placed.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ZoneUse {
    /// Stated in UTC.
    Utc,
    /// Converted by the calendar's own `VTIMEZONE`.
    Calendar,
    /// Converted by the system's zone of that name (the calendar defined none).
    System,
    /// A floating time, or a date, in this machine's zone.
    Floating,
    /// A zone neither the calendar nor the system knows, read as floating.
    Unresolved,
}

/// The zones one expansion converts through, resolved once each.
struct Zones<'a> {
    calendar: &'a BTreeMap<String, ZoneRules>,
    system: RefCell<BTreeMap<String, Option<SystemZone>>>,
    local: Option<SystemZone>,
}

/// One zone to convert through.
enum ZoneRef<'z> {
    Utc,
    Rules(&'z ZoneRules),
    System(String),
    Local,
}

impl<'a> Zones<'a> {
    fn over_calendar(calendar: &'a BTreeMap<String, ZoneRules>) -> Self {
        Self {
            calendar,
            system: RefCell::new(BTreeMap::new()),
            local: SystemZone::machine_zone(),
        }
    }

    /// The zone a time names, and how it was found.
    fn resolve_zone(&self, zone: Option<&str>) -> (ZoneRef<'a>, ZoneUse) {
        let Some(name) = zone else {
            return (ZoneRef::Local, ZoneUse::Floating);
        };
        if let Some(rules) = self.calendar.get(name) {
            return (ZoneRef::Rules(rules), ZoneUse::Calendar);
        }
        if matches!(
            name.to_ascii_uppercase().as_str(),
            "UTC" | "GMT" | "ETC/UTC" | "Z"
        ) {
            return (ZoneRef::Utc, ZoneUse::Utc);
        }
        let known = self
            .system
            .borrow_mut()
            .entry(name.to_owned())
            .or_insert_with(|| SystemZone::zone_named(name))
            .is_some();
        if known {
            (ZoneRef::System(name.to_owned()), ZoneUse::System)
        } else {
            (ZoneRef::Local, ZoneUse::Unresolved)
        }
    }

    fn offset_in(&self, zone: &ZoneRef<'_>, utc: i64) -> i64 {
        i64::from(match zone {
            ZoneRef::Utc => 0,
            ZoneRef::Rules(rules) => rules.zone_offset_at(utc),
            ZoneRef::System(name) => self
                .system
                .borrow()
                .get(name)
                .and_then(Option::as_ref)
                .and_then(|zone| zone.utc_offset_at(utc))
                .unwrap_or(0),
            ZoneRef::Local => self
                .local
                .as_ref()
                .and_then(|zone| zone.utc_offset_at(utc))
                .unwrap_or(0),
        })
    }

    /// **A wall-clock time in `zone` as an instant** (§3.3.5): of the offsets in force a day
    /// either side, the one that names this wall-clock time — the earlier one when both do (an
    /// overlap's first occurrence), and the earlier one when neither does (a gap, read with the
    /// offset before it). Zones change their offset at most once in two days.
    fn to_utc(&self, zone: &ZoneRef<'_>, local: i64) -> i64 {
        let guess = local - self.offset_in(zone, local);
        let before = self.offset_in(zone, guess - DAY);
        let after = self.offset_in(zone, guess + DAY);
        let names = |offset: i64| self.offset_in(zone, local - offset) == offset;
        if names(before) || !names(after) {
            local - before
        } else {
            local - after
        }
    }

    /// An instant as a wall-clock time in `zone`.
    fn to_local(&self, zone: &ZoneRef<'_>, utc: i64) -> i64 {
        utc + self.offset_in(zone, utc)
    }

    /// Whether wall-clock `local` exists in `zone`: not in a gap its clocks skip.
    fn exists(&self, zone: &ZoneRef<'_>, local: i64) -> bool {
        matches!(zone, ZoneRef::Utc) || self.to_local(zone, self.to_utc(zone, local)) == local
    }

    /// **The earliest wall-clock time in `zone` of any instant at or after `utc`**: the instant
    /// in the least offset in force a day either side (a zone changes its offset at most once
    /// in two days, and never back by a day).
    fn wall_from(&self, zone: &ZoneRef<'_>, utc: i64) -> i64 {
        utc + [utc - DAY, utc, utc + DAY]
            .into_iter()
            .map(|at| self.offset_in(zone, at))
            .min()
            .unwrap_or(0)
    }

    /// **The latest wall-clock time in `zone` of any instant at or before `utc`**: the instant
    /// in the greatest offset in force a day either side.
    fn wall_until(&self, zone: &ZoneRef<'_>, utc: i64) -> i64 {
        utc + [utc - DAY, utc, utc + DAY]
            .into_iter()
            .map(|at| self.offset_in(zone, at))
            .max()
            .unwrap_or(0)
    }

    /// **The earliest instant whose wall-clock time in `zone` is at or after `local`**: the
    /// wall-clock time read in the greatest offset in force a day either side of it.
    fn utc_from(&self, zone: &ZoneRef<'_>, local: i64) -> i64 {
        let guess = local - self.offset_in(zone, local);
        local
            - [guess - DAY, guess, guess + DAY]
                .into_iter()
                .map(|at| self.offset_in(zone, at))
                .max()
                .unwrap_or(0)
    }

    /// **The latest instant whose wall-clock time in `zone` is at or before `local`**: the
    /// wall-clock time read in the least offset in force a day either side of it.
    fn utc_until(&self, zone: &ZoneRef<'_>, local: i64) -> i64 {
        let guess = local - self.offset_in(zone, local);
        local
            - [guess - DAY, guess, guess + DAY]
                .into_iter()
                .map(|at| self.offset_in(zone, at))
                .min()
                .unwrap_or(0)
    }
}

// ── events ──────────────────────────────────────────────────────────────────────────────────

/// How an event's length is stated.
#[derive(Clone, Debug, PartialEq, Eq)]
enum EventLength {
    /// `DTEND`.
    Until(IcsTime),
    /// `DURATION`.
    Lasting(IcsDuration),
    /// Neither: a day for a date, nothing for a time (§3.6.1).
    Default,
    /// **An `RDATE` period's own end** (`start/end`, §3.3.9): the end of that one occurrence,
    /// not a length shared with the series — the period states both of its instants.
    PeriodEnd(IcsTime),
}

/// **One `VEVENT`**, as read.
#[derive(Clone, Debug)]
struct IcsEvent {
    uid: String,
    summary: String,
    location: String,
    description: String,
    cancelled: bool,
    start: IcsTime,
    length: EventLength,
    rules: Vec<RecurrenceRule>,
    dates: Vec<(IcsTime, Option<EventLength>)>,
    exceptions: Vec<IcsTime>,
    /// `RECURRENCE-ID`, and whether it reaches every later occurrence (`RANGE=THISANDFUTURE`).
    recurrence: Option<(IcsTime, bool)>,
}

impl IcsEvent {
    fn from_vevent(component: &IcsComponent, lossy: &mut bool) -> Option<Self> {
        let mut text = |name: &str| {
            component
                .first_line(name)
                .map_or_else(String::new, |property| {
                    let (text, substituted) = property_text(property);
                    *lossy |= substituted;
                    text
                })
        };
        let uid = text("UID");
        let summary = text("SUMMARY");
        let location = text("LOCATION");
        let description = text("DESCRIPTION");
        let cancelled = text("STATUS").trim().eq_ignore_ascii_case("CANCELLED");
        let start_property = component.first_line("DTSTART")?;
        let start = time_value(&start_property.value, start_property)?;
        let length = if let Some(end) = component.first_line("DTEND") {
            EventLength::Until(time_value(&end.value, end)?)
        } else if let Some(duration) = component.first_line("DURATION") {
            EventLength::Lasting(parse_duration(&duration.value)?)
        } else {
            EventLength::Default
        };
        let rules = component
            .lines_named("RRULE")
            .map(parse_rule)
            .collect::<Option<Vec<_>>>()?;
        let mut dates = Vec::new();
        for property in component.lines_named("RDATE") {
            let is_period = property
                .param("VALUE")
                .is_some_and(|value| value.eq_ignore_ascii_case("PERIOD"));
            for text in property
                .value
                .split(',')
                .filter(|text| !text.trim().is_empty())
            {
                if is_period || text.contains('/') {
                    let (from, to) = text.split_once('/')?;
                    let from = time_value(from, property)?;
                    let length = match parse_duration(to) {
                        Some(duration) => EventLength::Lasting(duration),
                        None => EventLength::PeriodEnd(time_value(to, property)?),
                    };
                    dates.push((from, Some(length)));
                } else {
                    dates.push((time_value(text, property)?, None));
                }
            }
        }
        let exceptions = component
            .lines_named("EXDATE")
            .map(time_values)
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .flatten()
            .collect();
        let recurrence = match component.first_line("RECURRENCE-ID") {
            Some(property) => Some((
                time_value(&property.value, property)?,
                property
                    .param("RANGE")
                    .is_some_and(|range| range.eq_ignore_ascii_case("THISANDFUTURE")),
            )),
            None => None,
        };
        Some(Self {
            uid,
            summary,
            location,
            description,
            cancelled,
            start,
            length,
            rules,
            dates,
            exceptions,
            recurrence,
        })
    }
}

/// **A series**: the event that recurs (if the feed carries it) and the occurrences it
/// overrides, by `UID`.
#[derive(Clone, Debug, Default)]
struct IcsSeries {
    master: Option<IcsEvent>,
    overrides: Vec<IcsEvent>,
}

/// **A calendar, read.**
#[derive(Clone, Debug, Default)]
pub(crate) struct IcsCalendar {
    /// The name the feed gives itself (`X-WR-CALNAME`), if it does.
    pub name: Option<String>,
    series: Vec<IcsSeries>,
    zones: BTreeMap<String, ZoneRules>,
    /// The events left out: no `DTSTART`, or a value that does not parse.
    pub unread: usize,
    /// Whether some text was not in the encoding it said and was read with substitutes.
    pub lossy: bool,
}

/// **Read `bytes` as a calendar.**
///
/// # Errors
///
/// [`IcsRefusal`]: past a ceiling, not a calendar, or not well formed.
pub(crate) fn read_calendar(bytes: &[u8]) -> Result<IcsCalendar, IcsRefusal> {
    let (calendars, mut lossy) = components(bytes)?;
    let mut calendar = IcsCalendar::default();
    let mut by_uid: BTreeMap<String, IcsSeries> = BTreeMap::new();
    let mut nameless: Vec<IcsSeries> = Vec::new();
    for object in &calendars {
        if calendar.name.is_none()
            && let Some(name) = object.first_line("X-WR-CALNAME")
        {
            calendar.name = Some(property_text(name).0);
        }
        for child in &object.children {
            match child.name.as_str() {
                "VTIMEZONE" => {
                    if let (Some(id), Some(rules)) =
                        (child.first_line("TZID"), ZoneRules::from_vtimezone(child))
                    {
                        calendar
                            .zones
                            .insert(id.value.trim().trim_start_matches('/').to_owned(), rules);
                    }
                }
                "VEVENT" => {
                    let Some(event) = IcsEvent::from_vevent(child, &mut lossy) else {
                        calendar.unread += 1;
                        continue;
                    };
                    let series = if event.uid.is_empty() {
                        nameless.push(IcsSeries::default());
                        nameless.last_mut().expect("just pushed")
                    } else {
                        by_uid.entry(event.uid.clone()).or_default()
                    };
                    if event.recurrence.is_some() {
                        series.overrides.push(event);
                    } else if series.master.is_none() {
                        series.master = Some(event);
                    } else {
                        // A second event under one UID with no RECURRENCE-ID: a feed that
                        // repeats an event. The first stands.
                        calendar.unread += 1;
                    }
                }
                _ => {}
            }
        }
    }
    calendar.series = by_uid.into_values().chain(nameless).collect();
    calendar.lossy = lossy;
    Ok(calendar)
}

/// **When an occurrence is.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OccurrenceSpan {
    /// All day: from `first` to the day before `until`.
    AllDay {
        /// The first day.
        first: CivilDate,
        /// The day after the last.
        until: CivilDate,
    },
    /// From `start` to `end`, seconds since 1970-01-01T00:00:00Z.
    Timed {
        /// The start.
        start: i64,
        /// The end (equal to the start for an event with no length).
        end: i64,
    },
}

/// **One occurrence of an event, inside the asked window.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CalendarOccurrence {
    /// The event's `UID`.
    pub uid: String,
    /// Its title.
    pub summary: String,
    /// Where.
    pub location: String,
    /// Its description.
    pub description: String,
    /// When.
    pub span: OccurrenceSpan,
    /// Whether it is one occurrence of a series.
    pub recurring: bool,
    /// How its times were placed.
    pub zone: ZoneUse,
    /// The instant it starts, for ordering (an all-day one's first day at midnight in this
    /// machine's zone).
    pub starts_at: i64,
}

/// **The occurrences between two instants**, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct EventsBetween {
    /// The occurrences that overlap the window, by start.
    pub occurrences: Vec<CalendarOccurrence>,
    /// A bound was reached: the window was narrowed to [`WINDOW_CEILING`], a rule walked
    /// [`PERIOD_CEILING`] periods or would have made more than [`CANDIDATE_CEILING`] candidates,
    /// or [`OCCURRENCE_CEILING`] occurrences were found. What is listed is right; what is past
    /// the bound is not listed.
    pub cut: bool,
    /// The periods the rules walked, all told: what a window costs.
    pub periods: u64,
}

/// **A series' clock**: its rule's end, and the times that exist, in the series' own zone. A
/// date-only series' candidates are days, and every day exists.
struct SeriesClock<'z, 'a> {
    until: Option<&'z IcsTime>,
    zone: &'z ZoneRef<'a>,
    zones: &'z Zones<'a>,
    date_only: bool,
}

impl RuleClock for SeriesClock<'_, '_> {
    fn is_past(&self, local: i64) -> bool {
        match self.until {
            Some(IcsTime::Utc(until)) => self.zones.to_utc(self.zone, local) > *until,
            Some(IcsTime::Local { seconds, .. }) => local > *seconds,
            Some(IcsTime::Date(days)) => local.div_euclid(DAY) > *days,
            None => false,
        }
    }

    fn exists(&self, local: i64) -> bool {
        self.date_only || self.zones.exists(self.zone, local)
    }
}

/// **One start of a series**, before its exceptions and overrides: its wall-clock time in the
/// series' zone, its identity, the instant it names when it was stated as one (an `RDATE` in
/// UTC or in a zone of its own — kept, so an hour a zone repeats does not move it), and its
/// own length when it states one (an `RDATE` period).
struct SeriesStart {
    local: i64,
    id: OccurrenceId,
    at: Option<i64>,
    length: Option<EventLength>,
}

/// An occurrence's identity for `EXDATE` and `RECURRENCE-ID`: the instant it starts, or its
/// day for an all-day series.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum OccurrenceId {
    Day(i64),
    At(i64),
}

impl IcsCalendar {
    /// How many events the calendar holds, series counted once.
    #[must_use]
    pub(crate) fn event_count(&self) -> usize {
        self.series.len()
    }

    /// **The occurrences that overlap `[from, to)`** (seconds since 1970-01-01T00:00:00Z), by
    /// start: every series expanded inside the window and nowhere else, its `EXDATE`s taken
    /// out, its overrides put in their occurrences' place, and every cancelled one left out.
    #[must_use]
    pub(crate) fn events_between(&self, from: i64, to: i64) -> EventsBetween {
        let mut answer = EventsBetween::default();
        let to = if to - from > WINDOW_CEILING {
            answer.cut = true;
            from + WINDOW_CEILING
        } else {
            to
        };
        if to <= from {
            return answer;
        }
        let zones = Zones::over_calendar(&self.zones);
        for series in &self.series {
            self.series_between(series, &zones, from, to, &mut answer);
            if answer.occurrences.len() >= OCCURRENCE_CEILING
                || answer.periods > ANSWER_PERIOD_CEILING
            {
                answer.cut = true;
                break;
            }
        }
        answer.occurrences.sort_by(|a, b| {
            a.starts_at
                .cmp(&b.starts_at)
                .then_with(|| a.uid.cmp(&b.uid))
        });
        answer.occurrences.truncate(OCCURRENCE_CEILING);
        answer
    }

    fn series_between(
        &self,
        series: &IcsSeries,
        zones: &Zones<'_>,
        from: i64,
        to: i64,
        answer: &mut EventsBetween,
    ) {
        let Some(master) = &series.master else {
            // Overrides whose series the feed does not carry stand on their own.
            for event in series.overrides.iter().filter(|event| !event.cancelled) {
                push_single(event, zones, from, to, true, answer);
            }
            return;
        };
        let recurring = !master.rules.is_empty() || !master.dates.is_empty();
        let (zone, zone_use) = zone_of(&master.start, zones);
        let date_only = matches!(master.start, IcsTime::Date(_));
        let start_local = local_of(&master.start, zones, &zone);
        let instance_of = |local: i64| {
            if date_only {
                OccurrenceId::Day(local.div_euclid(DAY))
            } else {
                OccurrenceId::At(zones.to_utc(&zone, local))
            }
        };
        let instance_of_time = |time: &IcsTime| match time {
            IcsTime::Date(days) => OccurrenceId::Day(*days),
            _ if date_only => OccurrenceId::Day(local_of(time, zones, &zone).div_euclid(DAY)),
            IcsTime::Utc(seconds) => OccurrenceId::At(*seconds),
            IcsTime::Local {
                zone: named,
                seconds,
            } => {
                let (named, _) = zones.resolve_zone(named.as_deref());
                OccurrenceId::At(zones.to_utc(&named, *seconds))
            }
        };
        let exceptions: Vec<OccurrenceId> =
            master.exceptions.iter().map(instance_of_time).collect();
        let mut overrides: Vec<(OccurrenceId, bool, &IcsEvent)> = series
            .overrides
            .iter()
            .filter_map(|event| {
                let (id, future) = event.recurrence.as_ref()?;
                Some((instance_of_time(id), *future, event))
            })
            .collect();
        overrides.sort_by_key(|(instance, _, _)| *instance);
        // **Whether the series makes the occurrence `id`**: one of its `RDATE`s, or a start of
        // its rules (its `DTSTART` when it has none) — that one identity looked for, not the
        // starts between it and the window.
        let makes = |id: OccurrenceId, answer: &mut EventsBetween| {
            if master
                .dates
                .iter()
                .any(|(date, _)| instance_of_time(date) == id)
            {
                return true;
            }
            if master.rules.is_empty() {
                return instance_of(start_local) == id;
            }
            let (first, last) = match id {
                OccurrenceId::At(at) => {
                    let local = zones.to_local(&zone, at);
                    (local, local)
                }
                OccurrenceId::Day(day) => (day * DAY, day * DAY + DAY - 1),
            };
            master.rules.iter().any(|rule| {
                let found = rule.expand_starts(
                    start_local,
                    first,
                    last,
                    &SeriesClock {
                        until: rule.until.as_ref(),
                        zone: &zone,
                        zones,
                        date_only,
                    },
                );
                answer.periods += found.periods;
                answer.cut |= found.cut;
                found
                    .starts
                    .into_iter()
                    .any(|local| instance_of(local) == id)
            })
        };
        // **An override's own occurrence** is where the override says, however far that is from
        // the start it replaces: it is placed on its own span, when the series makes the
        // occurrence it names, and the starts between cost nothing.
        for (id, _, event) in &overrides {
            if event.cancelled || exceptions.contains(id) {
                continue;
            }
            if let Some(occurrence) = single_in(event, zones, from, to, recurring)
                && makes(*id, answer)
            {
                keep(occurrence, answer);
            }
        }
        // **Where the other starts are looked for**, as wall-clock spans in the series' zone. An
        // occurrence overlaps `[from, to)` when it starts before `to` and ends after `from`, so
        // a start is looked for from `from` less the longest an occurrence lasts. A start a
        // THISANDFUTURE override moves is looked for where that move — made on the override's
        // own clock, so read through its zone's offsets either side — brings it into the
        // window, from the override's own occurrence up to the next such override's.
        let master_length = length_bound(master, &master.length, &master.start, zones, date_only);
        let mut windows = vec![(
            zones.wall_from(&zone, from - master_length),
            zones.wall_until(&zone, to),
        )];
        let futures: Vec<(OccurrenceId, &IcsEvent)> = overrides
            .iter()
            .filter(|(_, future, _)| *future)
            .map(|(id, _, event)| (*id, *event))
            .collect();
        for (index, (id, event)) in futures.iter().enumerate() {
            if event.cancelled {
                continue;
            }
            let (event_zone, _) = zone_of(&event.start, zones);
            let (low, high) = match id {
                OccurrenceId::At(at) => {
                    let event_date_only = matches!(event.start, IcsTime::Date(_));
                    let length =
                        length_bound(event, &event.length, &event.start, zones, event_date_only);
                    let shift = local_of(&event.start, zones, &event_zone)
                        - zones.to_local(&event_zone, *at);
                    let low = zones.utc_from(
                        &event_zone,
                        zones.wall_from(&event_zone, from - length) - shift,
                    );
                    let high =
                        zones.utc_until(&event_zone, zones.wall_until(&event_zone, to) - shift);
                    (
                        zones.wall_from(&zone, low.max(*at)),
                        zones.wall_until(&zone, high),
                    )
                }
                OccurrenceId::Day(day) => {
                    let length = length_bound(event, &event.length, &event.start, zones, true);
                    let shift = local_of(&event.start, zones, &event_zone) - day * DAY;
                    (
                        (zones.wall_from(&zone, from - length) - shift).max(day * DAY),
                        zones.wall_until(&zone, to) - shift,
                    )
                }
            };
            let high = match futures.get(index + 1) {
                Some((OccurrenceId::At(next), _)) => high.min(zones.wall_until(&zone, *next)),
                Some((OccurrenceId::Day(next), _)) => high.min(next * DAY + DAY - 1),
                None => high,
            };
            if low <= high {
                windows.push((low, high));
            }
        }
        windows.sort_unstable();
        let mut spans: Vec<(i64, i64)> = Vec::new();
        for (low, high) in windows {
            match spans.last_mut() {
                Some(span) if low <= span.1 => span.1 = span.1.max(high),
                _ => spans.push((low, high)),
            }
        }
        let mut starts: Vec<SeriesStart> = Vec::new();
        for &(first, last) in &spans {
            for rule in &master.rules {
                let found = rule.expand_starts(
                    start_local,
                    first,
                    last,
                    &SeriesClock {
                        until: rule.until.as_ref(),
                        zone: &zone,
                        zones,
                        date_only,
                    },
                );
                answer.periods += found.periods;
                answer.cut |= found.cut;
                starts.extend(found.starts.into_iter().map(|local| SeriesStart {
                    local,
                    id: instance_of(local),
                    at: None,
                    length: None,
                }));
            }
            if master.rules.is_empty() && start_local >= first && start_local <= last {
                starts.push(SeriesStart {
                    local: start_local,
                    id: instance_of(start_local),
                    at: None,
                    length: None,
                });
            }
        }
        // An `RDATE` is looked for on its own span: a period that began long before the window
        // and runs into it is in it.
        for (date, length) in &master.dates {
            let id = instance_of_time(date);
            let (local, at, starts_at) = match id {
                OccurrenceId::At(instant) => {
                    (zones.to_local(&zone, instant), Some(instant), instant)
                }
                OccurrenceId::Day(day) => {
                    (day * DAY, None, zones.to_utc(&ZoneRef::Local, day * DAY))
                }
            };
            let own = length.as_ref().map_or(master_length, |length| {
                length_bound(master, length, date, zones, date_only)
            });
            let in_span = spans
                .iter()
                .any(|&(first, last)| local >= first && local <= last);
            if in_span || (starts_at >= from - own && starts_at < to) {
                starts.push(SeriesStart {
                    local,
                    id,
                    at,
                    length: length.clone(),
                });
            }
        }
        // One start per occurrence: an `RDATE` that names a start a rule makes is that start,
        // with the period's own length when it states one.
        starts.sort_by_key(|start| (start.id, start.length.is_none()));
        starts.dedup_by_key(|start| start.id);
        for start in starts {
            let instance = start.id;
            // An overridden occurrence was placed above, as its override says.
            if exceptions.contains(&instance) || overrides.iter().any(|(id, _, _)| *id == instance)
            {
                continue;
            }
            // The latest THISANDFUTURE override before this occurrence.
            let future = overrides
                .iter()
                .rev()
                .find(|(id, future, _)| *future && *id < instance);
            match future {
                Some((id, _, event)) => {
                    if event.cancelled {
                        continue;
                    }
                    // Moved as the override moved, on the override's own clock (§3.8.4.4): this
                    // occurrence's instant read in the override's zone, then shifted by the
                    // override's move in that zone's wall-clock time; given its length and
                    // its words.
                    let (event_zone, event_use) = zone_of(&event.start, zones);
                    let event_local = match id {
                        OccurrenceId::At(at) => {
                            let shift = local_of(&event.start, zones, &event_zone)
                                - zones.to_local(&event_zone, *at);
                            let instant =
                                start.at.unwrap_or_else(|| zones.to_utc(&zone, start.local));
                            zones.to_local(&event_zone, instant) + shift
                        }
                        OccurrenceId::Day(day) => {
                            start.local + local_of(&event.start, zones, &event_zone) - day * DAY
                        }
                    };
                    let length = event.length.clone();
                    push_occurrence(
                        event,
                        &length,
                        event_local,
                        None,
                        &event_zone,
                        event_use,
                        zones,
                        from,
                        to,
                        recurring,
                        date_only,
                        answer,
                    );
                }
                None => {
                    if master.cancelled {
                        continue;
                    }
                    let length = start.length.unwrap_or_else(|| master.length.clone());
                    push_occurrence(
                        master,
                        &length,
                        start.local,
                        start.at,
                        &zone,
                        zone_use,
                        zones,
                        from,
                        to,
                        recurring,
                        date_only,
                        answer,
                    );
                }
            }
        }
    }
}

/// The zone a time is stated in.
fn zone_of<'a>(time: &IcsTime, zones: &Zones<'a>) -> (ZoneRef<'a>, ZoneUse) {
    match time {
        IcsTime::Utc(_) => (ZoneRef::Utc, ZoneUse::Utc),
        IcsTime::Date(_) => (ZoneRef::Local, ZoneUse::Floating),
        IcsTime::Local { zone, .. } => zones.resolve_zone(zone.as_deref()),
    }
}

/// A time as wall-clock seconds in `zone`.
fn local_of(time: &IcsTime, zones: &Zones<'_>, zone: &ZoneRef<'_>) -> i64 {
    match time {
        IcsTime::Date(days) => days * DAY,
        IcsTime::Utc(seconds) => zones.to_local(zone, *seconds),
        IcsTime::Local {
            seconds,
            zone: named,
        } => {
            let (named, _) = zones.resolve_zone(named.as_deref());
            zones.to_local(zone, zones.to_utc(&named, *seconds))
        }
    }
}

/// A time as an instant.
fn utc_of(time: &IcsTime, zones: &Zones<'_>, zone: &ZoneRef<'_>) -> i64 {
    match time {
        IcsTime::Utc(seconds) => *seconds,
        IcsTime::Date(days) => zones.to_utc(&ZoneRef::Local, days * DAY),
        IcsTime::Local { seconds, .. } => zones.to_utc(zone, *seconds),
    }
}

/// **How long one occurrence of `event` lasts at most, in seconds**, when `length` ends it and
/// it starts at `start` (the event's own start, or an `RDATE` period's): exact where the length
/// is stated as instants, as [`push_occurrence`] places the end; a day over where it is stated
/// in days, whose length moves with the zone's offset (and for an all-day one, whose days are
/// this machine's).
fn length_bound(
    event: &IcsEvent,
    length: &EventLength,
    start: &IcsTime,
    zones: &Zones<'_>,
    date_only: bool,
) -> i64 {
    let instant = |time: &IcsTime| {
        let (zone, _) = zone_of(time, zones);
        utc_of(time, zones, &zone)
    };
    if date_only {
        let start_day = match start {
            IcsTime::Date(days) => *days,
            IcsTime::Utc(seconds) | IcsTime::Local { seconds, .. } => seconds.div_euclid(DAY),
        };
        let days = match length {
            EventLength::Until(IcsTime::Date(end)) => (end - event_start_day(event)).max(1),
            EventLength::PeriodEnd(IcsTime::Date(end)) => (end - start_day).max(1),
            EventLength::Lasting(duration) => {
                (duration.days + duration.seconds.div_euclid(DAY)).max(1)
            }
            EventLength::Until(_) | EventLength::PeriodEnd(_) | EventLength::Default => 1,
        };
        return days * DAY + DAY;
    }
    match length {
        EventLength::Until(end) => (instant(end) - instant(&event.start)).max(0),
        EventLength::PeriodEnd(end) => (instant(end) - instant(start)).max(0),
        EventLength::Lasting(duration) => {
            let slack = if duration.days == 0 { 0 } else { DAY };
            (duration.days * DAY + duration.seconds).max(0) + slack
        }
        EventLength::Default => 0,
    }
}

/// An event that does not recur (or an override), placed if it overlaps the window.
fn push_single(
    event: &IcsEvent,
    zones: &Zones<'_>,
    from: i64,
    to: i64,
    recurring: bool,
    answer: &mut EventsBetween,
) {
    if let Some(occurrence) = single_in(event, zones, from, to, recurring) {
        keep(occurrence, answer);
    }
}

/// An event's own occurrence, where it states it, if it overlaps `[from, to)`.
fn single_in(
    event: &IcsEvent,
    zones: &Zones<'_>,
    from: i64,
    to: i64,
    recurring: bool,
) -> Option<CalendarOccurrence> {
    let (zone, zone_use) = zone_of(&event.start, zones);
    let date_only = matches!(event.start, IcsTime::Date(_));
    let local = local_of(&event.start, zones, &zone);
    occurrence_in(
        event,
        &event.length,
        local,
        None,
        &zone,
        zone_use,
        zones,
        from,
        to,
        recurring,
        date_only,
    )
}

/// An occurrence found in the window, kept while the answer holds fewer than
/// [`OCCURRENCE_CEILING`]; past that, the answer is cut.
fn keep(occurrence: CalendarOccurrence, answer: &mut EventsBetween) {
    if answer.occurrences.len() >= OCCURRENCE_CEILING {
        answer.cut = true;
    } else {
        answer.occurrences.push(occurrence);
    }
}

/// **One occurrence starting at wall-clock `local` in `zone`**, kept if it overlaps the window
/// ([`occurrence_in`]).
#[allow(
    clippy::too_many_arguments,
    reason = "one occurrence's facts, each from a different place in the series"
)]
fn push_occurrence(
    event: &IcsEvent,
    length: &EventLength,
    local: i64,
    at: Option<i64>,
    zone: &ZoneRef<'_>,
    zone_use: ZoneUse,
    zones: &Zones<'_>,
    from: i64,
    to: i64,
    recurring: bool,
    date_only: bool,
    answer: &mut EventsBetween,
) {
    if answer.occurrences.len() >= OCCURRENCE_CEILING {
        answer.cut = true;
        return;
    }
    if let Some(occurrence) = occurrence_in(
        event, length, local, at, zone, zone_use, zones, from, to, recurring, date_only,
    ) {
        answer.occurrences.push(occurrence);
    }
}

/// **One occurrence starting at wall-clock `local` in `zone`** — at the instant `at` when the
/// start was stated as one — ended by `length`, if it overlaps `[from, to)` (one with no
/// length, if it starts inside).
#[allow(
    clippy::too_many_arguments,
    reason = "one occurrence's facts, each from a different place in the series"
)]
fn occurrence_in(
    event: &IcsEvent,
    length: &EventLength,
    local: i64,
    at: Option<i64>,
    zone: &ZoneRef<'_>,
    zone_use: ZoneUse,
    zones: &Zones<'_>,
    from: i64,
    to: i64,
    recurring: bool,
    date_only: bool,
) -> Option<CalendarOccurrence> {
    if date_only {
        let first = local.div_euclid(DAY);
        let until = match length {
            EventLength::Until(end) => match end {
                IcsTime::Date(days) => first + (days - event_start_day(event)).max(1),
                _ => first + 1,
            },
            EventLength::PeriodEnd(end) => match end {
                IcsTime::Date(days) => (*days).max(first + 1),
                _ => first + 1,
            },
            EventLength::Lasting(duration) => {
                first + (duration.days + duration.seconds.div_euclid(DAY)).max(1)
            }
            EventLength::Default => first + 1,
        };
        let start = zones.to_utc(&ZoneRef::Local, first * DAY);
        let end = zones.to_utc(&ZoneRef::Local, until * DAY);
        return (start < to && end > from).then(|| CalendarOccurrence {
            uid: event.uid.clone(),
            summary: event.summary.clone(),
            location: event.location.clone(),
            description: event.description.clone(),
            span: OccurrenceSpan::AllDay {
                first: CivilDate::of_days(first),
                until: CivilDate::of_days(until),
            },
            recurring,
            zone: ZoneUse::Floating,
            starts_at: start,
        });
    }
    let start = at.unwrap_or_else(|| zones.to_utc(zone, local));
    let end = match length {
        // The same exact length for every occurrence (§3.8.5.3): the stated end less the
        // stated start.
        EventLength::Until(end) => {
            let (end_zone, _) = zone_of(end, zones);
            let stated_start = {
                let (start_zone, _) = zone_of(&event.start, zones);
                utc_of(&event.start, zones, &start_zone)
            };
            start + (utc_of(end, zones, &end_zone) - stated_start).max(0)
        }
        // Days are wall-clock days in the event's zone; the rest is exact, from the start's own
        // instant (one stated as an instant keeps it, in an hour a zone repeats too).
        EventLength::Lasting(duration) if duration.days == 0 => start + duration.seconds,
        EventLength::Lasting(duration) => {
            zones.to_utc(zone, local + duration.days * DAY) + duration.seconds
        }
        EventLength::PeriodEnd(end) => {
            let (end_zone, _) = zone_of(end, zones);
            utc_of(end, zones, &end_zone)
        }
        EventLength::Default => start,
    }
    .max(start);
    let overlaps = if end == start {
        start >= from && start < to
    } else {
        start < to && end > from
    };
    overlaps.then(|| CalendarOccurrence {
        uid: event.uid.clone(),
        summary: event.summary.clone(),
        location: event.location.clone(),
        description: event.description.clone(),
        span: OccurrenceSpan::Timed { start, end },
        recurring,
        zone: zone_use,
        starts_at: start,
    })
}

/// The day an all-day event's own `DTSTART` names.
fn event_start_day(event: &IcsEvent) -> i64 {
    match event.start {
        IcsTime::Date(days) => days,
        IcsTime::Utc(seconds) | IcsTime::Local { seconds, .. } => seconds.div_euclid(DAY),
    }
}

#[cfg(test)]
#[path = "ics_reader_tests.rs"]
mod tests;
