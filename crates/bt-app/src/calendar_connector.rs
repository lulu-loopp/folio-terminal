//! **Calendars read from a private ICS address** (0.5.0 T-05-ICS-READER, plan ticket 16;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §6.1, revision (l)).
//!
//! A calendar is read the way every calendar program subscribes to one: the person pastes the
//! private address the provider gives for it — Google Calendar's *secret address in iCal
//! format*, an Outlook calendar *published* as ICS, any `https://` or `webcal://` feed — and Folio
//! fetches that address and reads it ([`crate::ics_reader`]). No OAuth, no account, no write:
//! the address is the whole credential, and a read is all it allows.
//!
//! # What it promises
//!
//! - **The address is a secret.** It lives only in the system's secret store, under the key
//!   `calendar:<id>` (`bt_platform::secret_store`); `settings.json` holds the calendar's name, the
//!   host the address names, and how long a read is answered from before the feed is read again
//!   (`bt_persist::CalendarAccountV1`). It is held in a [`CalendarAddress`], which no `Debug`
//!   prints and whose bytes are overwritten when it goes; the request is made from slices of it
//!   ([`FeedPlace`]), and no log line, no error and no outcome carries it — the diagnostics line
//!   names the host and nothing after it ([`calendar_outcome_line`]).
//! - **One plain `GET`.** The fetch is [`bt_platform::http::https_get`], the system's own HTTPS
//!   stack (WinHTTP, `NSURLSession`): port 443, the system's trust, a body cap of
//!   [`FEED_CEILING`]. That door sends no request header of the caller's, so there is no `ETag`
//!   and no `If-None-Match`: a feed is fetched whole, and fetched again only when the copy this
//!   process holds is older than the calendar's refresh (`refresh_minutes`, 30 by default).
//! - **No provider words reach the page.** A refused fetch is a kind ([`HttpsRefusal`]) and the
//!   page says one of four words ([`CalendarTestOutcome`]); the system's sentence for a fetch that
//!   found nothing to answer it — which on macOS composes the URL into itself — is dropped on the
//!   worker, unread.
//!
//! # Where it runs
//!
//! [`CalendarErrands::begin_calendar_errand`] is the door: one `folio-calendar` worker per errand
//! (at most [`CALENDAR_ERRANDS_CEILING`] at once), which fetches the address from the secret store
//! with the `WorkerCtx` it is lent, makes the request, reads the feed, writes one line to the
//! diagnostics log and hands the outcome to the caller's answer, once. The window waits on
//! nothing here (`window_waits.tsv`, `# completions`).
#![allow(
    dead_code,
    reason = "T-05-CONNECTOR-TOOLS until 2027-01-31: the calendar tools (0.5.0 plan ticket 27) are the first callers of `calendar_events_between` and readers of its answer"
)]

use std::collections::BTreeMap;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use bt_platform::admission::WorkerCtx;
use bt_platform::http::HttpsRefusal;
use bt_platform::secret_store::{SecretError, SecretKey, SecretStore, SecretValue};

use crate::i18n::Text;
use crate::ics_reader::{EventsBetween, FEED_CEILING, IcsCalendar, IcsRefusal};

#[cfg(test)]
#[path = "calendar_connector_tests.rs"]
mod tests;

/// **The most errands out at once.** One more is refused at the door.
pub(crate) const CALENDAR_ERRANDS_CEILING: usize = 4;

/// **The room the address field has**: a private feed address is a long URL (an Outlook one runs
/// past two hundred bytes), and a masked field's room is taken once and never grown.
pub(crate) const CALENDAR_ADDRESS_ROOM: usize = 2048;

/// Each of the request's phases (resolve, connect, send, receive) may take this long.
const FEED_PHASE_TIMEOUT: Duration = Duration::from_secs(20);

/// The whole fetch, body included, may take this long.
const FEED_BUDGET: Duration = Duration::from_secs(60);

/// **A calendar's private address**, held as bytes that are overwritten when it goes, printed by
/// nothing: its `Debug` says what it is, never what it holds.
pub(crate) struct CalendarAddress(Vec<u8>);

impl CalendarAddress {
    /// The address as it was pasted.
    pub(crate) fn from_pasted(text: String) -> Self {
        Self(text.into_bytes())
    }

    /// **The address the secret store kept**, if it is text — as every pasted one is.
    fn from_kept(value: &SecretValue) -> Option<Self> {
        let text = std::str::from_utf8(value.bytes()).ok()?;
        Some(Self(text.as_bytes().to_vec()))
    }

    /// The address as the secret store keeps it.
    fn to_kept(&self) -> SecretValue {
        SecretValue::new(self.0.clone())
    }

    /// The address, for the one place it goes: the request.
    fn reveal_for_fetch(&self) -> &str {
        // Built from text and never changed.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }
}

impl fmt::Debug for CalendarAddress {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CalendarAddress(<private address>)")
    }
}

impl Drop for CalendarAddress {
    fn drop(&mut self) {
        // The whole allocation, its spare room included: a pasted address arrives in the buffer
        // a masked field held, which is larger than the address (`MailSecret`'s reasoning).
        crate::text_field::wipe_bytes(&mut self.0);
    }
}

/// **Where a feed is fetched from**: the host, and the path with its query — slices of the
/// address, never copies. The path is the secret part (Google's carries `private-<token>`), so
/// `Debug` shows the host alone.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct FeedPlace<'a> {
    /// The host, which the certificate is checked against.
    pub host: &'a str,
    /// The path from its leading slash, the query included, the fragment left off.
    pub path: &'a str,
}

impl fmt::Debug for FeedPlace<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FeedPlace({} <private path>)", self.host)
    }
}

/// **The place `address` names**, if it is a feed this door can fetch: `https://`, or the
/// `webcal://` and `webcals://` a calendar link carries (the same feed over HTTPS — every provider
/// that writes `webcal://` serves the feed over TLS); a host that is a DNS name or an IPv4
/// address, with no user name and no port but 443; a path of printable ASCII (a URL's own
/// characters, anything else percent-encoded), or none. The fragment is the browser's and is
/// left off.
///
/// What it refuses, it refuses because the house `GET` cannot honour it: that door speaks TLS on
/// port 443 to a host name, and nothing else — so `http://` (a calendar's private address in the
/// clear), another port, and an IPv6 literal are not feeds here.
#[must_use]
pub(crate) fn feed_place(address: &str) -> Option<FeedPlace<'_>> {
    let address = address.trim();
    let rest = ["https://", "webcal://", "webcals://"]
        .into_iter()
        .find_map(|scheme| {
            address
                .get(..scheme.len())
                .filter(|head| head.eq_ignore_ascii_case(scheme))
                .map(|_| &address[scheme.len()..])
        })?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(end);
    let host = authority.strip_suffix(":443").unwrap_or(authority);
    if host.contains([':', '@', '[', ']']) || !bt_persist::is_mail_host(host) {
        return None;
    }
    let path = after.split('#').next().unwrap_or_default();
    let path = match path.as_bytes().first() {
        None => "/",
        Some(b'/') => path,
        // A query with no path (`https://host?x`) is a URL a feed is never published at.
        Some(_) => return None,
    };
    path.bytes()
        .all(|byte| byte.is_ascii_graphic())
        .then_some(FeedPlace { host, path })
}

/// **What the caller names**: the calendar, the key its address is kept under, the host the
/// diagnostics line may name, and how long a read is answered from before the feed is read
/// again. Nothing secret.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CalendarAccount {
    /// The calendar's id, `c<number>`.
    pub id: String,
    /// Its generation: a copy read under another is not answered from.
    pub generation: u64,
    /// The host its address names, as `settings.json` records it.
    pub host: String,
    /// Where its address is kept.
    pub address_key: SecretKey,
    /// How long a read is answered from.
    pub refresh: Duration,
}

/// **One thing to do with a calendar.**
#[derive(Debug)]
pub(crate) enum CalendarErrand {
    /// **Keep `address` in the secret store under the calendar's key**, replacing what was kept
    /// there.
    KeepAddress {
        /// The address as it was pasted.
        address: CalendarAddress,
    },
    /// **Delete the address kept under the calendar's key**: the calendar is being removed.
    ForgetAddress,
    /// **Whether an address is kept under the calendar's key**, read from the store's list of keys
    /// and never fetched.
    HasAddress,
    /// **Fetch the feed and read it** (Settings ▸ Connectors' `Test`): how many events it holds.
    Test,
    /// **The occurrences between two instants** (seconds since 1970, UTC): the model the
    /// calendar tools (plan ticket 27) read.
    Events {
        /// From, inclusive.
        from: i64,
        /// To, exclusive.
        to: i64,
    },
}

impl CalendarErrand {
    /// The errand's name in the diagnostics line.
    fn errand_word(&self) -> &'static str {
        match self {
            Self::KeepAddress { .. } => "keep-address",
            Self::ForgetAddress => "forget-address",
            Self::HasAddress => "has-address",
            Self::Test => "test",
            Self::Events { .. } => "events",
        }
    }
}

/// **The occurrences asked for, and when the feed they came from was fetched.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CalendarEvents {
    /// The occurrences.
    pub between: EventsBetween,
    /// When the feed was fetched: now, or the copy held since then.
    pub fetched_at: SystemTime,
    /// Whether the answer came from the copy held rather than a fetch.
    pub from_copy: bool,
}

/// **What an errand found.**
#[derive(Debug)]
pub(crate) enum CalendarAnswer {
    /// The address is kept.
    AddressKept,
    /// No address is kept under the key any more; `true` when one was there.
    AddressForgotten(bool),
    /// Whether an address is kept under the key.
    AddressThere(bool),
    /// The feed was fetched and read: this many events.
    Read {
        /// The events the feed holds.
        events: usize,
    },
    /// The occurrences asked for.
    Events(Box<CalendarEvents>),
}

/// **Why an errand failed.** Folio's words: nothing of the address, nothing a server said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CalendarError {
    /// No address is kept under the calendar's key.
    NoAddress,
    /// What is kept is not text, so it is no address.
    AddressNotText,
    /// What is kept is not a feed this door fetches ([`feed_place`]).
    NotAFeed,
    /// **The server answered and refused**: this status (a reset address is `404`).
    Refused {
        /// The HTTP status.
        status: u32,
    },
    /// The server answered `200` with a body past [`FEED_CEILING`].
    TooLarge,
    /// **Nothing answered**: the name, the connection, TLS, a deadline.
    Unreachable,
    /// The body is not a calendar, by this kind.
    NotACalendar(IcsRefusal),
    /// **The secret store refused**: its error names the key and the step, never the value.
    SecretStore(SecretError),
    /// The errand's worker panicked; what it did is not known.
    Panicked,
}

impl fmt::Display for CalendarError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoAddress => f.write_str("no address is kept for this calendar"),
            Self::AddressNotText => f.write_str("what is kept for this calendar is not an address"),
            Self::NotAFeed => f.write_str("the address kept is not an https or webcal feed"),
            Self::Refused { status } => write!(f, "the server answered {status}"),
            Self::TooLarge => f.write_str("the feed is longer than a calendar is read"),
            Self::Unreachable => f.write_str("the server could not be reached"),
            Self::NotACalendar(refusal) => write!(f, "the feed is not a calendar ({refusal:?})"),
            Self::SecretStore(error) => write!(f, "the secret store refused: {error}"),
            Self::Panicked => f.write_str("the errand ended in a fault of Folio's own"),
        }
    }
}

impl std::error::Error for CalendarError {}

impl CalendarError {
    /// **The error's class, in Folio's words**, for the diagnostics line: no address, no
    /// server's words, no system sentence.
    pub(crate) fn outcome_word(&self) -> String {
        match self {
            Self::NoAddress => "no-address".to_owned(),
            Self::AddressNotText => "address-not-text".to_owned(),
            Self::NotAFeed => "not-a-feed".to_owned(),
            Self::Refused { status } => format!("refused-{status}"),
            Self::TooLarge => "too-large".to_owned(),
            Self::Unreachable => "unreachable".to_owned(),
            Self::NotACalendar(refusal) => match refusal {
                IcsRefusal::TooLarge => "not-a-calendar-too-large",
                IcsRefusal::LineTooLong => "not-a-calendar-line-too-long",
                IcsRefusal::TooManyComponents => "not-a-calendar-too-many-components",
                IcsRefusal::NotACalendar => "not-a-calendar",
                IcsRefusal::Malformed => "not-a-calendar-malformed",
            }
            .to_owned(),
            Self::SecretStore(_) => "secret-store-refused".to_owned(),
            Self::Panicked => "panicked".to_owned(),
        }
    }
}

/// **What Test says**: four words and nothing else — no server's words, no host, no address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CalendarTestOutcome {
    /// The feed was fetched and read as a calendar.
    Reachable,
    /// The server answered and refused (a reset address, a revoked share), or the calendar's own
    /// state refused before anything was sent.
    Refused,
    /// A body came back that is not a calendar: a sign-in page, an error page, a feed past the
    /// ceiling.
    NotACalendar,
    /// Nothing answered.
    Unreachable,
}

impl CalendarTestOutcome {
    /// **The word for an errand's outcome.** Total: every [`CalendarError`] is one of the four.
    #[must_use]
    pub(crate) fn of(outcome: &Result<CalendarAnswer, CalendarError>) -> Self {
        let Err(error) = outcome else {
            return Self::Reachable;
        };
        match error {
            CalendarError::Refused { .. }
            | CalendarError::NoAddress
            | CalendarError::AddressNotText
            | CalendarError::NotAFeed
            | CalendarError::SecretStore(_)
            | CalendarError::Panicked => Self::Refused,
            CalendarError::TooLarge | CalendarError::NotACalendar(_) => Self::NotACalendar,
            CalendarError::Unreachable => Self::Unreachable,
        }
    }

    /// The word, in the window's language.
    #[must_use]
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Reachable => Text::CalendarOutcomeReachable.text(),
            Self::Refused => Text::MailOutcomeRefused.text(),
            Self::NotACalendar => Text::CalendarOutcomeNotACalendar.text(),
            Self::Unreachable => Text::MailOutcomeUnreachable.text(),
        }
    }
}

/// **Why the door started no errand.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CalendarNotStarted {
    /// [`CALENDAR_ERRANDS_CEILING`] errands are out.
    Busy,
    /// The system started no thread, with its words.
    NoThread(String),
}

/// **How a feed is fetched**: the product's is [`https_get`](bt_platform::http::https_get); a
/// test's answers from what it planted, and counts.
pub(crate) type CalendarFetch =
    Arc<dyn Fn(FeedPlace<'_>) -> Result<Vec<u8>, HttpsRefusal> + Send + Sync>;

/// **Where an errand's diagnostics line goes.**
pub(crate) type CalendarNote = Arc<dyn Fn(&str) + Send + Sync>;

/// **The product's fetch**: one `GET` over the system's HTTPS stack, under Folio's one
/// `User-Agent` (`docs/PRIVACY.md`), the body capped at [`FEED_CEILING`] — a longer one is
/// refused there, before the reader sees a byte of it.
fn fetch_over_https(place: FeedPlace<'_>) -> Result<Vec<u8>, HttpsRefusal> {
    bt_platform::http::https_get(&bt_platform::http::HttpsGet {
        host: place.host,
        path: place.path,
        user_agent: crate::update::USER_AGENT,
        phase_timeout: FEED_PHASE_TIMEOUT,
        budget: FEED_BUDGET,
        cap: FEED_CEILING,
    })
}

/// **A feed read, held for the calendar's refresh**: the generation it was read under, which
/// of the calendar's fetches read it, when.
struct HeldFeed {
    generation: u64,
    fetch: u64,
    fetched: Instant,
    fetched_at: SystemTime,
    calendar: Arc<IcsCalendar>,
}

/// **The feeds held, and each calendar's address epoch.** A keep or a forget of a calendar's
/// address drops its copy and moves its epoch on, as it begins and again as it ends; a fetch
/// notes the epoch before it reads the address and holds what it read only when the epoch is
/// still that one. So a fetch that was out while the address was replaced or forgotten answers
/// its own requester and leaves no copy behind (0.5.0 T-05-ICS-READER review, P2-8).
///
/// Each fetch of a calendar is numbered as it begins, and what it read is held only when no
/// fetch of that calendar begun after it is held already: of two fetches out at once, the
/// later one's feed stands, whichever ends last (0.5.0 T-05-ICS-READER review r2, P2-4).
#[derive(Default)]
struct HeldFeeds {
    feeds: BTreeMap<String, HeldFeed>,
    epochs: BTreeMap<String, u64>,
    fetches: BTreeMap<String, u64>,
}

/// Where a fetch of a calendar began: the address epoch then, and the fetch's own number.
#[derive(Clone, Copy)]
struct FetchBegun {
    epoch: u64,
    fetch: u64,
}

impl HeldFeeds {
    /// The address epoch of calendar `id`.
    fn epoch(&self, id: &str) -> u64 {
        self.epochs.get(id).copied().unwrap_or(0)
    }

    /// A fetch of calendar `id` begins: its epoch and its number, the next after every fetch
    /// of it begun before.
    fn fetch_begins(&mut self, id: &str) -> FetchBegun {
        let epoch = self.epoch(id);
        let fetches = self.fetches.entry(id.to_owned()).or_insert(0);
        *fetches = fetches.wrapping_add(1);
        FetchBegun {
            epoch,
            fetch: *fetches,
        }
    }

    /// Whether what the fetch `begun` read is calendar `id`'s to hold: its address has not
    /// moved since, and no fetch of it begun later is held.
    fn holds_as_newest(&self, id: &str, begun: FetchBegun) -> bool {
        self.epoch(id) == begun.epoch
            && self
                .feeds
                .get(id)
                .is_none_or(|feed| feed.fetch < begun.fetch)
    }

    /// Drop calendar `id`'s copy and move its epoch on: its address is being replaced or
    /// forgotten, or just was.
    fn address_moved(&mut self, id: &str) {
        self.feeds.remove(id);
        let epoch = self.epochs.entry(id.to_owned()).or_insert(0);
        *epoch = epoch.wrapping_add(1);
    }
}

/// **The door**: the secret store the addresses are kept in, the fetch, the diagnostics line's
/// sink, the feeds read, and the count of errands out.
pub(crate) struct CalendarErrands {
    secrets: Arc<SecretStore>,
    fetch: CalendarFetch,
    note: CalendarNote,
    held: Arc<Mutex<HeldFeeds>>,
    out: Arc<AtomicUsize>,
}

/// One errand's place in the count, given back when its worker ends (or never starts).
struct CalendarPlace(Arc<AtomicUsize>);

impl Drop for CalendarPlace {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl CalendarErrands {
    /// **The product's door**: the system's HTTPS stack, the secret store of the account whose
    /// data folder is `data_folder` and whose home is `home` (`SecretStore::for_account`), and the
    /// diagnostics log.
    pub(crate) fn for_the_product(data_folder: &std::path::Path, home: &std::path::Path) -> Self {
        Self::over(
            Arc::new(fetch_over_https),
            SecretStore::for_account(data_folder, home),
            Arc::new(|line: &str| crate::diagnostics::note(line)),
        )
    }

    /// A door fetching with `fetch`, its addresses in `secrets`, its lines to `note`.
    pub(crate) fn over(fetch: CalendarFetch, secrets: SecretStore, note: CalendarNote) -> Self {
        Self {
            secrets: Arc::new(secrets),
            fetch,
            note,
            held: Arc::new(Mutex::new(HeldFeeds::default())),
            out: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// **Run `errand` for `account` on a worker of its own**, and hand its outcome to `answer`,
    /// once, on that worker. Returns at once.
    ///
    /// # Errors
    ///
    /// [`CalendarNotStarted::Busy`] while [`CALENDAR_ERRANDS_CEILING`] errands are out, or the
    /// system's refusal of a thread; `answer` is then never called.
    pub(crate) fn begin_calendar_errand(
        &self,
        account: CalendarAccount,
        errand: CalendarErrand,
        answer: impl FnOnce(Result<CalendarAnswer, CalendarError>) + Send + 'static,
    ) -> Result<(), CalendarNotStarted> {
        if self
            .out
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < CALENDAR_ERRANDS_CEILING).then_some(count + 1)
            })
            .is_err()
        {
            return Err(CalendarNotStarted::Busy);
        }
        let place = CalendarPlace(Arc::clone(&self.out));
        let secrets = Arc::clone(&self.secrets);
        let fetch = Arc::clone(&self.fetch);
        let note = Arc::clone(&self.note);
        let held = Arc::clone(&self.held);
        bt_platform::spawn_at_priority(
            "folio-calendar",
            bt_platform::ThreadPriority::BelowNormal,
            move |worker| {
                let place = place;
                let word = errand.errand_word();
                let host = match errand {
                    CalendarErrand::KeepAddress { .. }
                    | CalendarErrand::ForgetAddress
                    | CalendarErrand::HasAddress => "the secret store",
                    CalendarErrand::Test | CalendarErrand::Events { .. } => account.host.as_str(),
                };
                // Contained (`contained_panic::contain`): a panic in the errand is its answer,
                // `Panicked`, not the process's end.
                let outcome = crate::contained_panic::contain(|| {
                    run_calendar_errand(worker, &secrets, &*fetch, &held, &account, errand)
                })
                .unwrap_or(Err(CalendarError::Panicked));
                note(&calendar_outcome_line(word, host, &outcome));
                drop(secrets);
                drop(place);
                answer(outcome);
            },
        )
        .map(drop)
        .map_err(|error| CalendarNotStarted::NoThread(error.to_string()))
    }

    /// **The occurrences of `account` between `from` and `to`** (seconds since 1970, UTC, `to`
    /// exclusive), handed to `answer` with when the feed was fetched: the copy held when it is
    /// younger than the calendar's refresh and of its generation, else a fetch. The window is at
    /// most `ics_reader::WINDOW_CEILING` wide, and an answer cut there or at a ceiling says so
    /// (`EventsBetween::cut`).
    ///
    /// # Errors
    ///
    /// As [`Self::begin_calendar_errand`].
    pub(crate) fn calendar_events_between(
        &self,
        account: CalendarAccount,
        from: i64,
        to: i64,
        answer: impl FnOnce(Result<CalendarAnswer, CalendarError>) + Send + 'static,
    ) -> Result<(), CalendarNotStarted> {
        self.begin_calendar_errand(account, CalendarErrand::Events { from, to }, answer)
    }
}

/// The held feeds, a poisoned lock read through: no change to them spans a panic (each is one
/// insert, one remove or one count).
fn held_feeds(held: &Mutex<HeldFeeds>) -> std::sync::MutexGuard<'_, HeldFeeds> {
    held.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// **The errand, on its worker.**
fn run_calendar_errand(
    worker: &WorkerCtx,
    secrets: &SecretStore,
    fetch: &(dyn Fn(FeedPlace<'_>) -> Result<Vec<u8>, HttpsRefusal> + Send + Sync),
    held: &Mutex<HeldFeeds>,
    account: &CalendarAccount,
    errand: CalendarErrand,
) -> Result<CalendarAnswer, CalendarError> {
    match errand {
        CalendarErrand::KeepAddress { address } => {
            // A copy read under the address being replaced is not this address's, nor is one a
            // fetch that is out now would hold: the epoch moves before the store and after it.
            held_feeds(held).address_moved(&account.id);
            let kept = secrets
                .store_secret(worker, &account.address_key, &address.to_kept())
                .map(|()| CalendarAnswer::AddressKept)
                .map_err(CalendarError::SecretStore);
            held_feeds(held).address_moved(&account.id);
            kept
        }
        CalendarErrand::ForgetAddress => {
            held_feeds(held).address_moved(&account.id);
            let forgotten = secrets
                .delete_secret(worker, &account.address_key)
                .map(CalendarAnswer::AddressForgotten)
                .map_err(CalendarError::SecretStore);
            held_feeds(held).address_moved(&account.id);
            forgotten
        }
        CalendarErrand::HasAddress => secrets
            .secret_keys(worker)
            .map(|keys| CalendarAnswer::AddressThere(keys.contains(&account.address_key)))
            .map_err(CalendarError::SecretStore),
        CalendarErrand::Test => {
            let feed = read_feed(worker, secrets, fetch, held, account)?;
            Ok(CalendarAnswer::Read {
                events: feed.calendar.event_count(),
            })
        }
        CalendarErrand::Events { from, to } => {
            let copy = held_feeds(held)
                .feeds
                .get(&account.id)
                .filter(|feed| {
                    feed.generation == account.generation
                        && feed.fetched.elapsed() < account.refresh
                })
                .map(|feed| (Arc::clone(&feed.calendar), feed.fetched_at));
            let (calendar, fetched_at, from_copy) = match copy {
                Some((calendar, fetched_at)) => (calendar, fetched_at, true),
                None => {
                    let feed = read_feed(worker, secrets, fetch, held, account)?;
                    (feed.calendar, feed.fetched_at, false)
                }
            };
            Ok(CalendarAnswer::Events(Box::new(CalendarEvents {
                between: calendar.events_between(from, to),
                fetched_at,
                from_copy,
            })))
        }
    }
}

/// What [`read_feed`] read, and when.
struct FreshFeed {
    calendar: Arc<IcsCalendar>,
    fetched_at: SystemTime,
}

/// **The calendar's feed, fetched and read now**, and held for its refresh — unless the
/// calendar's address was replaced or forgotten while this was out, or a fetch of it begun
/// later is held already ([`HeldFeeds`]). The address
/// is fetched from the store, the request made from slices of it, and the address overwritten
/// when this returns.
fn read_feed(
    worker: &WorkerCtx,
    secrets: &SecretStore,
    fetch: &(dyn Fn(FeedPlace<'_>) -> Result<Vec<u8>, HttpsRefusal> + Send + Sync),
    held: &Mutex<HeldFeeds>,
    account: &CalendarAccount,
) -> Result<FreshFeed, CalendarError> {
    let begun = held_feeds(held).fetch_begins(&account.id);
    let kept = secrets
        .fetch_secret(worker, &account.address_key)
        .map_err(CalendarError::SecretStore)?
        .ok_or(CalendarError::NoAddress)?;
    let address = CalendarAddress::from_kept(&kept).ok_or(CalendarError::AddressNotText)?;
    drop(kept);
    let place = feed_place(address.reveal_for_fetch()).ok_or(CalendarError::NotAFeed)?;
    let body = fetch(place).map_err(|refusal| match refusal {
        HttpsRefusal::Status(status) => CalendarError::Refused { status },
        HttpsRefusal::Body(_) => CalendarError::TooLarge,
        // The system's sentence is dropped here, unread: it may quote the address.
        HttpsRefusal::NoAnswer(_) => CalendarError::Unreachable,
    })?;
    drop(address);
    let fetched = Instant::now();
    let fetched_at = SystemTime::now();
    let calendar =
        Arc::new(crate::ics_reader::read_calendar(&body).map_err(CalendarError::NotACalendar)?);
    let mut feeds = held_feeds(held);
    if feeds.holds_as_newest(&account.id, begun) {
        feeds.feeds.insert(
            account.id.clone(),
            HeldFeed {
                generation: account.generation,
                fetch: begun.fetch,
                fetched,
                fetched_at,
                calendar: Arc::clone(&calendar),
            },
        );
    }
    drop(feeds);
    Ok(FreshFeed {
        calendar,
        fetched_at,
    })
}

/// **The diagnostics line of one errand**: what, where, and how it ended — the host and never
/// the address, never an event's words, never a server's.
pub(crate) fn calendar_outcome_line(
    word: &str,
    host: &str,
    outcome: &Result<CalendarAnswer, CalendarError>,
) -> String {
    let ended = match outcome {
        Ok(CalendarAnswer::AddressKept) => "kept".to_owned(),
        Ok(CalendarAnswer::AddressForgotten(true)) => "deleted".to_owned(),
        Ok(CalendarAnswer::AddressForgotten(false)) => "none was kept".to_owned(),
        Ok(CalendarAnswer::AddressThere(true)) => "one is kept".to_owned(),
        Ok(CalendarAnswer::AddressThere(false)) => "none is kept".to_owned(),
        Ok(CalendarAnswer::Read { events }) => format!("read, {events} events"),
        Ok(CalendarAnswer::Events(events)) => format!(
            "{} occurrences{}{}",
            events.between.occurrences.len(),
            if events.from_copy {
                ", from the copy held"
            } else {
                ", fetched"
            },
            if events.between.cut { ", cut" } else { "" }
        ),
        Err(error) => format!("failed: {}", error.outcome_word()),
    };
    format!("calendar: {word} at {host}: {ended}")
}
