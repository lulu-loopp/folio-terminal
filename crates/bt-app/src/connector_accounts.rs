//! **Settings ▸ Connectors: the mail accounts** (0.5.0 T-05-CONNECTOR-ACCOUNTS, plan ticket 11b;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §6.1, revision (l)).
//!
//! The owner of the accounts the Connectors page adds, removes and tests, out of `Runtime`: the
//! window reads the records and the rows' notes, it does not own them.
//!
//! - **The record** (`bt_persist::MailAccountV1`) lives in `settings.json` under
//!   `connectors.mail` and holds nothing secret. **The app password** lives only in the system's
//!   secret store, under the key `mail:<id>` ([`password_key_of`]) — the key the mail door fetches
//!   by ([`mail_account_of`] hands the door the same key).
//! - **The record is durable before the secret moves, either way** (Codex review of T-05-11b,
//!   P1): each record carries its state ([`MailAccountStateV1`]), and [`advance_connectors`]
//!   moves an account on only once `settings.json` is known to hold the state before the step.
//! - **Add** writes the record as `Keeping`; once the file holds it, the pasted password is kept
//!   through the mail door's [`MailErrand::KeepPassword`] on its `folio-mail` worker; the record
//!   then says `Kept`. A start that finds a record `Keeping` asks the store
//!   ([`MailErrand::HasPassword`]) and the record becomes `Kept` or `NotKept` — so a password is
//!   never kept for an account the file does not name. The password is moved out of the page's
//!   field into a [`MailSecret`] (the field is left empty, its bytes not copied), and the secret is
//!   overwritten when the worker drops it after the store.
//! - **Remove** writes the record as `Removing`; once the file holds it, the secret is deleted
//!   ([`MailErrand::ForgetPassword`]) and then the record. A start that finds a record `Removing`
//!   deletes again. A refused delete, or one the door did not begin, leaves the record
//!   `Removing` and its row says so: the store is asked ([`MailErrand::HasPassword`]) before a
//!   refused one says anything else, and the record is `Kept` again only on the store's word —
//!   the file never names an account as kept whose password is gone.
//! - **A refused write of `settings.json`** ends the step before the secret moves: the add is
//!   dropped and the form says so, the removal is put back and its row says so.
//! - **An errand whose worker panicked** ([`ConnectorAnswer::Lost`]) leaves the record in
//!   its pending state, for the next start to settle.
//! - **Test** runs [`MailErrand::Connect`], the login every other errand takes, on both servers,
//!   and says one of four words ([`MailTestOutcome`]). No server's words reach the page.
//!
//! Every errand's answer is queued here and the window is woken ([`ConnectorDoor`]); the window
//! adopts the answers on its own turn ([`adopt_connector_answer`]).
//!
//! **The calendars** (0.5.0 T-05-ICS-READER) are the same life on the same machinery: the record
//! (`bt_persist::CalendarAccountV1`) under `connectors.calendar`, its private ICS address under
//! `calendar:<id>` ([`address_key_of`]), the same four states, the same add, removal and settlement
//! — their errands run on the calendar door ([`CalendarErrands`], its `folio-calendar` worker).
//! Ids never collide across the two lists (`m<n>` and `c<n>` from one count), so a note, an add
//! and an answer are found by id alone. Test fetches the feed and reads it, and says one of four
//! words of its own ([`CalendarTestOutcome`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock};

use bt_persist::{
    CalendarAccountV1, ConnectorsV1, MailAccountStateV1, MailAccountV1, MailSecurityV1,
    MailServerV1,
};
use bt_platform::secret_store::{SecretError, SecretKey, SecretKind};
use bt_platform::tls::TlsError;

use crate::calendar_connector::{
    CalendarAccount, CalendarAddress, CalendarAnswer, CalendarErrand, CalendarErrands,
    CalendarError, CalendarNotStarted, CalendarTestOutcome,
};
use crate::i18n::Text;
use crate::mail_connector::{
    MailAccount, MailAccountKey, MailAnswer, MailErrand, MailErrands, MailError, MailNotStarted,
    MailSecret, MailSecurity, MailServer,
};

/// **What Test says**: four words and nothing else — no server's words, no host, no address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MailTestOutcome {
    /// Both servers took the login.
    Connected,
    /// A server, or the account's own state, refused: the password, the login, or the
    /// conversation.
    Refused,
    /// A server offered no TLS, or its TLS failed.
    NoTls,
    /// A server could not be reached, or the connection ended.
    Unreachable,
}

impl MailTestOutcome {
    /// **The word for an errand's outcome.** Total: every `MailError` is one of the four.
    ///
    /// - TLS that could not be had — no `STARTTLS`, a handshake or certificate the system
    ///   refused, plaintext where TLS should be — is **No TLS**.
    /// - A name that did not resolve, an address that did not answer, a deadline, a connection
    ///   that ended or failed under the session, is **Unreachable**.
    /// - Everything else is a refusal of the account: the password, the login, a command, an
    ///   answer the client would not take, and no password kept for the account.
    #[must_use]
    pub(crate) fn of(outcome: &Result<MailAnswer, MailError>) -> Self {
        let Err(error) = outcome else {
            return Self::Connected;
        };
        match error {
            MailError::NoTls { .. } => Self::NoTls,
            MailError::Tls(tls) => match tls {
                TlsError::CertificateRefused { .. }
                | TlsError::Handshake { .. }
                | TlsError::PlaintextBeforeHandshake
                | TlsError::PlaintextTooLong
                | TlsError::RenegotiationRefused
                | TlsError::Refused { .. }
                | TlsError::Unsupported => Self::NoTls,
                TlsError::Unresolved { .. }
                | TlsError::Unreachable { .. }
                | TlsError::TimedOut(_)
                | TlsError::Closed(_)
                | TlsError::Transport { .. } => Self::Unreachable,
            },
            MailError::Cut { .. } => Self::Unreachable,
            MailError::NoLoginOffered
            | MailError::PasswordRefused { .. }
            | MailError::Refused { .. }
            | MailError::RecipientRefused { .. }
            | MailError::DataRefused { .. }
            | MailError::LineTooLong
            | MailError::LiteralTooLong { .. }
            | MailError::ResponseTooLong
            | MailError::Garbled { .. }
            | MailError::RecordMismatch { .. }
            | MailError::NoSuchMessage { .. }
            | MailError::NoPassword
            | MailError::PasswordNotText
            | MailError::SecretStore(_)
            | MailError::Panicked => Self::Refused,
        }
    }

    /// The word, in the window's language.
    #[must_use]
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Connected => Text::MailOutcomeConnected.text(),
            Self::Refused => Text::MailOutcomeRefused.text(),
            Self::NoTls => Text::MailOutcomeNoTls.text(),
            Self::Unreachable => Text::MailOutcomeUnreachable.text(),
        }
    }
}

/// **The key an account's app password is kept under**: `mail:<id>`.
///
/// # Errors
///
/// The store's refusal of an id it would not mint ([`SecretError::MalformedKey`]): an id this
/// page wrote is always one it takes.
pub(crate) fn password_key_of(id: &str) -> Result<SecretKey, SecretError> {
    SecretKey::new(SecretKind::Mail, id)
}

/// The door's word for a server's TLS.
fn security_of(security: MailSecurityV1) -> MailSecurity {
    match security {
        MailSecurityV1::Implicit => MailSecurity::Implicit,
        MailSecurityV1::StartTls => MailSecurity::StartTls,
    }
}

/// The door's server of a record's server.
fn server_of(server: &MailServerV1) -> MailServer {
    MailServer {
        host: server.host.clone(),
        port: server.port,
        security: security_of(server.security),
    }
}

/// **What the mail door is handed for `record`**: its id and generation, its login, the key its
/// password is kept under, and its servers. `None` for a record whose id the store would not
/// take, which no record this page wrote has.
#[must_use]
pub(crate) fn mail_account_of(record: &MailAccountV1) -> Option<MailAccount> {
    Some(MailAccount {
        account: MailAccountKey {
            id: record.id.clone(),
            generation: record.generation,
        },
        login: record.login.clone(),
        password_key: password_key_of(&record.id).ok()?,
        imap: server_of(&record.imap),
        smtp: server_of(&record.smtp),
    })
}

/// **The key a calendar's address is kept under**: `calendar:<id>`.
///
/// # Errors
///
/// The store's refusal of an id it would not mint: an id this page wrote is always one it takes.
pub(crate) fn address_key_of(id: &str) -> Result<SecretKey, SecretError> {
    SecretKey::new(SecretKind::Calendar, id)
}

/// **What the calendar door is handed for `record`**: its id and generation, the host its
/// address names, the key the address is kept under, and its refresh. `None` for a record whose
/// id the store would not take, which no record this page wrote has.
#[must_use]
pub(crate) fn calendar_account_of(record: &CalendarAccountV1) -> Option<CalendarAccount> {
    Some(CalendarAccount {
        id: record.id.clone(),
        generation: record.generation,
        host: record.host.clone(),
        address_key: address_key_of(&record.id).ok()?,
        refresh: std::time::Duration::from_secs(u64::from(record.refresh_minutes) * 60),
    })
}

/// **Why the calendar form is not a calendar yet**: its address row says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CalendarDraftRefusal {
    /// The address is empty.
    Missing,
    /// The address is not a feed the calendar door fetches
    /// ([`crate::calendar_connector::feed_place`]).
    NotAFeed,
}

impl CalendarDraftRefusal {
    /// The sentence the address row says in place of its own.
    #[must_use]
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Missing => Text::MailRefusalMissing.text(),
            Self::NotAFeed => Text::CalendarRefusalAddress.text(),
        }
    }
}

/// **The calendar record the form makes**, under the id `c<number>` and generation 1, its state
/// [`MailAccountStateV1::Keeping`] and its refresh the default: the host is the address's, the
/// name the one given or else the host. The address is read here to be checked and its host
/// taken, and is not kept.
///
/// # Errors
///
/// The address's [`CalendarDraftRefusal`].
pub(crate) fn draft_calendar_record(
    name: &str,
    address: &str,
    number: u64,
) -> Result<CalendarAccountV1, CalendarDraftRefusal> {
    if address.trim().is_empty() {
        return Err(CalendarDraftRefusal::Missing);
    }
    let place =
        crate::calendar_connector::feed_place(address).ok_or(CalendarDraftRefusal::NotAFeed)?;
    let host = place.host.to_ascii_lowercase();
    let name = name.trim();
    Ok(CalendarAccountV1 {
        id: format!("c{number}"),
        generation: 1,
        name: if name.is_empty() {
            host.clone()
        } else {
            name.to_owned()
        },
        host,
        refresh_minutes: bt_persist::DEFAULT_CALENDAR_REFRESH_MINUTES,
        state: MailAccountStateV1::Keeping,
    })
}

/// **Which list a record stands in.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConnectorKind {
    /// `connectors.mail`.
    Mail,
    /// `connectors.calendar`.
    Calendar,
}

/// **One record of either list**, as the settlement reads it.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ConnectorRecord<'a> {
    /// A mail account.
    Mail(&'a MailAccountV1),
    /// A calendar.
    Calendar(&'a CalendarAccountV1),
}

impl<'a> ConnectorRecord<'a> {
    /// The record's id.
    fn record_id(self) -> &'a str {
        match self {
            Self::Mail(record) => &record.id,
            Self::Calendar(record) => &record.id,
        }
    }

    /// Where the record stands with its secret.
    fn record_state(self) -> MailAccountStateV1 {
        match self {
            Self::Mail(record) => record.state,
            Self::Calendar(record) => record.state,
        }
    }

    /// The record's generation.
    fn record_generation(self) -> u64 {
        match self {
            Self::Mail(record) => record.generation,
            Self::Calendar(record) => record.generation,
        }
    }
}

/// **Every record of both lists**, the mail accounts first.
fn every_record(connectors: &ConnectorsV1) -> impl Iterator<Item = ConnectorRecord<'_>> {
    connectors
        .mail
        .iter()
        .map(ConnectorRecord::Mail)
        .chain(connectors.calendar.iter().map(ConnectorRecord::Calendar))
}

/// The record `id`, in whichever list holds it.
fn record_of<'a>(connectors: &'a ConnectorsV1, id: &str) -> Option<ConnectorRecord<'a>> {
    every_record(connectors).find(|record| record.record_id() == id)
}

/// **One field of the add form**, as a refusal names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MailField {
    /// The address.
    Address,
    /// The incoming server, `host:port`.
    Incoming,
    /// The outgoing server, `host:port`.
    Outgoing,
    /// The app password.
    Password,
}

/// **Why the form is not an account yet.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DraftRefusal {
    /// The field is empty.
    Missing(MailField),
    /// The field is not `host:port` with a port from 1 to 65535.
    NotHostAndPort(MailField),
    /// The field is not a mail address, `name@domain`.
    NotAnAddress(MailField),
}

impl DraftRefusal {
    /// The field the refusal is about.
    #[must_use]
    pub(crate) fn field(self) -> MailField {
        match self {
            Self::Missing(field) | Self::NotHostAndPort(field) | Self::NotAnAddress(field) => field,
        }
    }

    /// The sentence the field's row says in place of its own.
    #[must_use]
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Missing(_) => Text::MailRefusalMissing.text(),
            Self::NotHostAndPort(_) => Text::MailRefusalHostPort.text(),
            Self::NotAnAddress(_) => Text::MailRefusalAddress.text(),
        }
    }
}

/// **What the form holds**, as text, with the two servers' TLS.
#[derive(Clone, Copy, Debug)]
pub(crate) struct MailForm<'a> {
    /// The name the account is listed by; the address when empty.
    pub name: &'a str,
    /// The mail address.
    pub address: &'a str,
    /// The login; the address when empty.
    pub login: &'a str,
    /// The incoming server, `host:port`.
    pub incoming: &'a str,
    /// Its TLS.
    pub incoming_security: MailSecurityV1,
    /// The outgoing server, `host:port`.
    pub outgoing: &'a str,
    /// Its TLS.
    pub outgoing_security: MailSecurityV1,
    /// Whether the password field holds anything. Only that: the password itself is never read
    /// here.
    pub has_password: bool,
}

/// `host:port`, the host an IP address or a DNS name ([`bt_persist::is_mail_host`]) and the port
/// from 1 to 65535; the host without brackets for an IPv6 literal.
fn host_and_port(text: &str) -> Option<(String, u16)> {
    let text = text.trim();
    let (host, port) = text.rsplit_once(':')?;
    let host = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    let port: u16 = port.parse().ok().filter(|port| *port > 0)?;
    bt_persist::is_mail_host(host).then(|| (host.to_owned(), port))
}

/// **The record the form makes**, under the id `m<number>` and generation 1, its state
/// [`MailAccountStateV1::Keeping`] (it is written before its password is kept) — or the first
/// field that refuses, top to bottom.
///
/// # Errors
///
/// The first [`DraftRefusal`] of the form.
pub(crate) fn draft_record(
    form: &MailForm<'_>,
    number: u64,
) -> Result<MailAccountV1, DraftRefusal> {
    let address = form.address.trim();
    if address.is_empty() {
        return Err(DraftRefusal::Missing(MailField::Address));
    }
    if !bt_persist::is_mail_address(address) {
        return Err(DraftRefusal::NotAnAddress(MailField::Address));
    }
    let server = |text: &str, field: MailField, security: MailSecurityV1| {
        if text.trim().is_empty() {
            return Err(DraftRefusal::Missing(field));
        }
        let (host, port) = host_and_port(text).ok_or(DraftRefusal::NotHostAndPort(field))?;
        Ok(MailServerV1 {
            host,
            port,
            security,
        })
    };
    let imap = server(form.incoming, MailField::Incoming, form.incoming_security)?;
    let smtp = server(form.outgoing, MailField::Outgoing, form.outgoing_security)?;
    if !form.has_password {
        return Err(DraftRefusal::Missing(MailField::Password));
    }
    let or_address = |text: &str| {
        let text = text.trim();
        if text.is_empty() {
            address.to_owned()
        } else {
            text.to_owned()
        }
    };
    Ok(MailAccountV1 {
        id: format!("m{number}"),
        generation: 1,
        name: or_address(form.name),
        address: address.to_owned(),
        login: or_address(form.login),
        imap,
        smtp,
        state: MailAccountStateV1::Keeping,
    })
}

/// **What came back from one errand of the page's**, for the window to adopt.
#[derive(Debug)]
pub(crate) enum ConnectorAnswer {
    /// The password was kept: the record may say so now.
    Kept {
        /// The account's id.
        id: String,
    },
    /// The store did not keep the password: the record goes.
    NotKept {
        /// The account's id.
        id: String,
    },
    /// The secret is gone (or none was kept): the record may go now.
    Removed {
        /// The account's id.
        id: String,
    },
    /// The store refused the delete: the record stays.
    NotRemoved {
        /// The account's id.
        id: String,
    },
    /// Whether a password is kept for an account a start found pending.
    PasswordThere {
        /// The account's id.
        id: String,
        /// Whether one is.
        there: bool,
    },
    /// A test's word.
    Tested {
        /// The account's id.
        id: String,
        /// The record's generation the test ran on.
        generation: u64,
        /// The word.
        outcome: MailTestOutcome,
    },
    /// A calendar test's word.
    CalendarTested {
        /// The calendar's id.
        id: String,
        /// The record's generation the test ran on.
        generation: u64,
        /// The word.
        outcome: CalendarTestOutcome,
    },
    /// **The errand's worker panicked** ([`MailError::Panicked`]): what it did is not known,
    /// so the record keeps its pending state and the next start asks the store.
    Lost {
        /// The account's id.
        id: String,
    },
}

impl ConnectorAnswer {
    /// The account the answer is about.
    fn id(&self) -> &str {
        match self {
            Self::Kept { id }
            | Self::NotKept { id }
            | Self::Removed { id }
            | Self::NotRemoved { id }
            | Self::PasswordThere { id, .. }
            | Self::Tested { id, .. }
            | Self::CalendarTested { id, .. }
            | Self::Lost { id } => id,
        }
    }
}

/// **What a row says under its address**, beside what Test last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AccountNote {
    /// A test is out.
    Testing,
    /// What the last test said.
    Tested(MailTestOutcome),
    /// What a calendar's last test said.
    CalendarTested(CalendarTestOutcome),
    /// A removal is out.
    Removing,
    /// The store refused to delete the password, so the account stays.
    NotRemoved,
    /// The store is being asked whether a pending add's password is kept.
    Checking,
    /// An errand's worker panicked.
    Unfinished,
}

impl AccountNote {
    /// Whether an errand of the account's is out: its verbs answer nothing until it is back.
    #[must_use]
    pub(crate) fn is_out(self) -> bool {
        matches!(self, Self::Testing | Self::Removing | Self::Checking)
    }

    /// The note, in the window's language, on a mail account's line.
    #[must_use]
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Testing => Text::MailNoteTesting.text(),
            Self::Tested(outcome) => outcome.text(),
            Self::CalendarTested(outcome) => outcome.text(),
            Self::Removing => Text::MailNoteRemoving.text(),
            Self::NotRemoved => Text::MailNoteNotRemoved.text(),
            Self::Checking => Text::MailNoteChecking.text(),
            Self::Unfinished => Text::MailNoteUnfinished.text(),
        }
    }

    /// The note on a line of `kind`'s: a calendar's refused removal names its address, not an
    /// app password.
    #[must_use]
    pub(crate) fn text_of_kind(self, kind: ConnectorKind) -> &'static str {
        match (kind, self) {
            (ConnectorKind::Calendar, Self::NotRemoved) => Text::CalendarNoteNotRemoved.text(),
            _ => self.text(),
        }
    }
}

/// **Why the last add ended without an account**: the form's password row says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AddRefusal {
    /// The store did not keep the password.
    NotKept,
    /// `settings.json` could not take the record, or this process does not write it.
    NotWritten,
    /// Every account number has been handed out.
    NoNumber,
    /// The keep's worker panicked.
    Unfinished,
}

impl AddRefusal {
    /// The password row's sentence.
    #[must_use]
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::NotKept => Text::MailKeepRefused.text(),
            Self::NotWritten => Text::MailAddNotWritten.text(),
            Self::NoNumber => Text::MailAddNoNumber.text(),
            Self::Unfinished => Text::MailNoteUnfinished.text(),
        }
    }

    /// The calendar form's address row's sentence.
    #[must_use]
    pub(crate) fn calendar_text(self) -> &'static str {
        match self {
            Self::NotKept => Text::CalendarKeepRefused.text(),
            Self::NotWritten => Text::CalendarAddNotWritten.text(),
            Self::NoNumber => Text::CalendarAddNoNumber.text(),
            Self::Unfinished => Text::MailNoteUnfinished.text(),
        }
    }
}

/// **The secret an add carries until the file holds its record**: a mail account's app password
/// or a calendar's address.
enum PendingSecret {
    /// An app password.
    Password(MailSecret),
    /// A calendar's address.
    Address(CalendarAddress),
}

/// **Where the add under way stands.**
enum AddStage {
    /// The record is stored as `Keeping` and its write is on the way; the password waits here,
    /// never written, until the file holds the record.
    Writing(PendingSecret),
    /// The file holds the record; the keep errand is out.
    Keeping,
    /// The password is kept and the record is stored as `Kept`; its write is on the way.
    Finishing,
}

/// **The one add out**: its account, the window whose form asked for it, and its stage.
struct AddUnderWay {
    id: String,
    kind: ConnectorKind,
    window: winit::window::WindowId,
    stage: AddStage,
}

/// **The page's state between a press and its answer**, held by the application (every window's
/// page shows the same accounts). Its fields are this module's alone: the presses, the answers
/// and the advance below are the only things that move them (Codex review of T-05-11b, P2 — the
/// single writer of the add's asking window).
#[derive(Default)]
pub(crate) struct ConnectorRows {
    /// Each account's note, by id.
    notes: BTreeMap<String, AccountNote>,
    /// The add out, if one is: a second waits for it, so two adds never take one number.
    add: Option<AddUnderWay>,
    /// Why the last add ended without an account, and which form's it was.
    add_refused: Option<(ConnectorKind, AddRefusal)>,
    /// The pending accounts this run has already asked the store about, or lost an errand of:
    /// each is asked once a run.
    asked: BTreeSet<String>,
    /// The removals whose delete the store refused: still `Removing`, the store to be asked
    /// whether the password is there before the record says anything else (Codex second pass of
    /// T-05-11b, P1). A refusal says nothing about what the store holds.
    unconfirmed: BTreeSet<String>,
}

/// **What a step moved.**
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Moved {
    /// The records changed, so `settings.json` is owed a write.
    pub records_changed: bool,
    /// An add has ended in an account the file holds: this window's form is done.
    pub form_done: Option<winit::window::WindowId>,
    /// Which form that is: the mail form or the calendar form.
    pub done_kind: Option<ConnectorKind>,
}

/// The state of the record `id`, to change, in whichever list holds it.
fn state_mut<'a>(connectors: &'a mut ConnectorsV1, id: &str) -> Option<&'a mut MailAccountStateV1> {
    if let Some(record) = connectors.mail.iter_mut().find(|record| record.id == id) {
        return Some(&mut record.state);
    }
    connectors
        .calendar
        .iter_mut()
        .find(|record| record.id == id)
        .map(|record| &mut record.state)
}

/// The state the file holds for `id`, if it holds the record.
fn state_on_disk(on_disk: &ConnectorsV1, id: &str) -> Option<MailAccountStateV1> {
    record_of(on_disk, id).map(ConnectorRecord::record_state)
}

/// Take the record `id` out of the records; whether it was there.
fn drop_record(connectors: &mut ConnectorsV1, id: &str) -> bool {
    let before = connectors.mail.len() + connectors.calendar.len();
    connectors.mail.retain(|record| record.id != id);
    connectors.calendar.retain(|record| record.id != id);
    connectors.mail.len() + connectors.calendar.len() != before
}

impl ConnectorRows {
    /// Whether an add is out.
    #[must_use]
    pub(crate) fn add_is_out(&self) -> bool {
        self.add.is_some()
    }

    /// Why the last add of a mail account ended without one.
    #[must_use]
    pub(crate) fn add_refused(&self) -> Option<AddRefusal> {
        self.add_refused_of(ConnectorKind::Mail)
    }

    /// Why the last add of a calendar ended without one.
    #[must_use]
    pub(crate) fn calendar_add_refused(&self) -> Option<AddRefusal> {
        self.add_refused_of(ConnectorKind::Calendar)
    }

    /// Why the last add of `kind` ended without a record.
    fn add_refused_of(&self, kind: ConnectorKind) -> Option<AddRefusal> {
        self.add_refused
            .filter(|(refused, _)| *refused == kind)
            .map(|(_, refusal)| refusal)
    }

    /// What the last add came to is no longer said: the form opened again, or its password is
    /// being typed again.
    pub(crate) fn forget_add_refusal(&mut self) {
        self.add_refused = None;
    }

    /// A mail account's add refused before it began.
    pub(crate) fn refuse_add(&mut self, refusal: AddRefusal) {
        self.add_refused = Some((ConnectorKind::Mail, refusal));
    }

    /// A calendar's add refused before it began.
    pub(crate) fn refuse_calendar_add(&mut self, refusal: AddRefusal) {
        self.add_refused = Some((ConnectorKind::Calendar, refusal));
    }

    /// **Begin an add**: `record` (a [`draft_record`], so `Keeping`) is appended to the records
    /// and its number marked handed out; the password waits here until the file holds the record
    /// ([`advance_connectors`]), and `window`'s form is the one the account closes. The caller
    /// stores the records.
    pub(crate) fn begin_add(
        &mut self,
        connectors: &mut ConnectorsV1,
        record: MailAccountV1,
        password: MailSecret,
        window: winit::window::WindowId,
    ) {
        if let Some(number) = bt_persist::mail_account_number(&record.id) {
            connectors.minted = connectors.minted.max(number);
        }
        self.open_add(
            &record.id,
            ConnectorKind::Mail,
            PendingSecret::Password(password),
            window,
        );
        connectors.mail.push(record);
    }

    /// **Begin a calendar's add**, on [`Self::begin_add`]'s terms: `record` (a
    /// [`draft_calendar_record`], so `Keeping`) appended, its number marked handed out, and the
    /// address waiting here until the file holds the record.
    pub(crate) fn begin_calendar_add(
        &mut self,
        connectors: &mut ConnectorsV1,
        record: CalendarAccountV1,
        address: CalendarAddress,
        window: winit::window::WindowId,
    ) {
        if let Some(number) = bt_persist::calendar_account_number(&record.id) {
            connectors.minted = connectors.minted.max(number);
        }
        self.open_add(
            &record.id,
            ConnectorKind::Calendar,
            PendingSecret::Address(address),
            window,
        );
        connectors.calendar.push(record);
    }

    /// The add of `id` out, its secret waiting for the file.
    fn open_add(
        &mut self,
        id: &str,
        kind: ConnectorKind,
        secret: PendingSecret,
        window: winit::window::WindowId,
    ) {
        self.add_refused = None;
        self.add = Some(AddUnderWay {
            id: id.to_owned(),
            kind,
            window,
            stage: AddStage::Writing(secret),
        });
    }

    /// **`Test` on `record`**: begun only on an account whose password is kept and with no
    /// errand of its out.
    pub(crate) fn press_test(&mut self, door: &ConnectorDoor, record: &MailAccountV1) {
        if record.state != MailAccountStateV1::Kept
            || self.notes.get(&record.id).is_some_and(|note| note.is_out())
        {
            return;
        }
        if door.begin_test(record).is_ok() {
            self.notes.insert(record.id.clone(), AccountNote::Testing);
        }
    }

    /// **`Test` on the calendar `record`**: its feed fetched and read, on the same terms.
    pub(crate) fn press_calendar_test(&mut self, door: &ConnectorDoor, record: &CalendarAccountV1) {
        if record.state != MailAccountStateV1::Kept
            || self.notes.get(&record.id).is_some_and(|note| note.is_out())
        {
            return;
        }
        if door.begin_calendar_test(record).is_ok() {
            self.notes.insert(record.id.clone(), AccountNote::Testing);
        }
    }

    /// **`Remove` on the account `id`**: its record marked `Removing`, which the file must hold
    /// before the password is deleted ([`advance_connectors`]). Answers whether the records
    /// changed; the caller stores them. A record already `Removing` with no errand out (its
    /// delete not begun, or refused) is not changed: its note goes, and the next turn begins
    /// its delete, or asks the store first after a refused one.
    pub(crate) fn press_remove(&mut self, connectors: &mut ConnectorsV1, id: &str) -> bool {
        if self.notes.get(id).is_some_and(|note| note.is_out())
            || self.add.as_ref().is_some_and(|add| add.id == id)
        {
            return false;
        }
        let Some(state) = state_mut(connectors, id) else {
            return false;
        };
        if *state == MailAccountStateV1::Keeping {
            return false;
        }
        self.notes.remove(id);
        self.asked.remove(id);
        let changed = *state != MailAccountStateV1::Removing;
        *state = MailAccountStateV1::Removing;
        changed
    }

    /// A press refused because this process does not write `settings.json`.
    pub(crate) fn refuse_remove(&mut self, id: &str) {
        self.notes.insert(id.to_owned(), AccountNote::NotRemoved);
    }

    /// **What `record`'s line says after its address**, and whether its verbs answer nothing
    /// yet: the row's note, or else its state.
    #[must_use]
    pub(crate) fn line_of(&self, record: &MailAccountV1) -> (Option<&'static str>, bool) {
        self.line_for(ConnectorKind::Mail, &record.id, record.state)
    }

    /// **What a calendar's line says after its host**, on [`Self::line_of`]'s terms.
    #[must_use]
    pub(crate) fn calendar_line_of(
        &self,
        record: &CalendarAccountV1,
    ) -> (Option<&'static str>, bool) {
        self.line_for(ConnectorKind::Calendar, &record.id, record.state)
    }

    /// The line of the record `id` of `kind`, standing at `state`.
    fn line_for(
        &self,
        kind: ConnectorKind,
        id: &str,
        state: MailAccountStateV1,
    ) -> (Option<&'static str>, bool) {
        if let Some(note) = self.notes.get(id) {
            return (Some(note.text_of_kind(kind)), note.is_out());
        }
        match state {
            MailAccountStateV1::Kept => (None, false),
            MailAccountStateV1::Keeping => (Some(Text::MailNoteAdding.text()), true),
            MailAccountStateV1::NotKept => (
                Some(match kind {
                    ConnectorKind::Mail => Text::MailNoteNotKept.text(),
                    ConnectorKind::Calendar => Text::CalendarNoteNotKept.text(),
                }),
                false,
            ),
            MailAccountStateV1::Removing => (Some(Text::MailNoteRemoving.text()), true),
        }
    }
}

/// **Adopt one answer** into the records and the rows.
///
/// - `Kept`: the add's record says `Kept`; the form closes once the file holds that.
/// - `NotKept`: the add's record goes, and the form says why.
/// - `Removed`: the record goes, and its note.
/// - `NotRemoved`: the delete was refused, which says nothing about whether the password is
///   still there: the record stays `Removing`, its row says the removal was refused, and the
///   store is asked ([`advance_connectors`]).
/// - `PasswordThere` on a removal the store refused: the password is there, so the record says
///   `Kept` again; or it is gone, so the removal is done and the record goes.
/// - `PasswordThere`: a pending add a start found is `Kept` or `NotKept`.
/// - `Tested`: the row says the word, if the record still stands at that generation.
/// - `Lost`: the record keeps its pending state for the next start, and its row says so.
pub(crate) fn adopt_connector_answer(
    connectors: &mut ConnectorsV1,
    rows: &mut ConnectorRows,
    answer: ConnectorAnswer,
) -> Moved {
    let mut moved = Moved::default();
    let is_the_add = rows
        .add
        .as_ref()
        .is_some_and(|add| add.id == answer.id() && matches!(add.stage, AddStage::Keeping));
    match answer {
        ConnectorAnswer::Kept { id } => {
            if let Some(state) = state_mut(connectors, &id)
                && *state == MailAccountStateV1::Keeping
            {
                *state = MailAccountStateV1::Kept;
                moved.records_changed = true;
            }
            if is_the_add && let Some(add) = rows.add.as_mut() {
                add.stage = AddStage::Finishing;
            }
        }
        ConnectorAnswer::NotKept { id } => {
            moved.records_changed = drop_record(connectors, &id);
            if is_the_add && let Some(add) = rows.add.take() {
                rows.add_refused = Some((add.kind, AddRefusal::NotKept));
            }
        }
        ConnectorAnswer::Removed { id } => {
            rows.notes.remove(&id);
            moved.records_changed = drop_record(connectors, &id);
        }
        ConnectorAnswer::NotRemoved { id } => {
            if state_mut(connectors, &id)
                .is_some_and(|state| *state == MailAccountStateV1::Removing)
            {
                rows.unconfirmed.insert(id.clone());
                rows.notes.insert(id, AccountNote::NotRemoved);
            }
        }
        ConnectorAnswer::PasswordThere { id, there } => {
            if rows.notes.get(&id) == Some(&AccountNote::Checking) {
                rows.notes.remove(&id);
            }
            match state_mut(connectors, &id).map(|state| *state) {
                Some(MailAccountStateV1::Keeping) => {
                    if let Some(state) = state_mut(connectors, &id) {
                        *state = if there {
                            MailAccountStateV1::Kept
                        } else {
                            MailAccountStateV1::NotKept
                        };
                    }
                    moved.records_changed = true;
                }
                Some(MailAccountStateV1::Removing) if there => {
                    if let Some(state) = state_mut(connectors, &id) {
                        *state = MailAccountStateV1::Kept;
                    }
                    rows.notes.insert(id, AccountNote::NotRemoved);
                    moved.records_changed = true;
                }
                Some(MailAccountStateV1::Removing) => {
                    rows.notes.remove(&id);
                    moved.records_changed = drop_record(connectors, &id);
                }
                _ => {}
            }
        }
        ConnectorAnswer::Tested {
            id,
            generation,
            outcome,
        } => {
            if record_of(connectors, &id)
                .is_some_and(|record| record.record_generation() == generation)
                && rows.notes.get(&id) == Some(&AccountNote::Testing)
            {
                rows.notes.insert(id, AccountNote::Tested(outcome));
            }
        }
        ConnectorAnswer::CalendarTested {
            id,
            generation,
            outcome,
        } => {
            if record_of(connectors, &id)
                .is_some_and(|record| record.record_generation() == generation)
                && rows.notes.get(&id) == Some(&AccountNote::Testing)
            {
                rows.notes.insert(id, AccountNote::CalendarTested(outcome));
            }
        }
        ConnectorAnswer::Lost { id } => {
            if is_the_add && let Some(add) = rows.add.take() {
                rows.add_refused = Some((add.kind, AddRefusal::Unfinished));
            }
            rows.asked.insert(id.clone());
            if record_of(connectors, &id).is_some() {
                rows.notes.insert(id, AccountNote::Unfinished);
            } else {
                rows.notes.remove(&id);
            }
        }
    }
    moved
}

/// **Move every account one step on what `settings.json` is known to hold** (Codex review of
/// T-05-11b, P1): `on_disk` is that document's accounts, `write_refused` whether its last write
/// was refused. Run when a write is answered, when an errand is, and at the start.
///
/// - **The add**: its password is kept only once the file holds its record as `Keeping`, so a
///   password is never kept for an account the file does not name; a refused write drops the
///   record and the password, and the form says so. The form closes once the file holds the
///   record as `Kept` — or once that write was refused, the password being kept and the record in
///   force: the file is written again at the next write, and a start that finds the record
///   `Keeping` asks the store.
/// - **A removal**: the password is deleted only once the file holds the record as `Removing`,
///   so the file never names an account as kept whose password is gone; a refused write puts the
///   record back as the file holds it, and its row says the removal was refused. A start that
///   finds a record `Removing` deletes again: deleting what is gone is an answer too. A delete
///   the door did not start (its workers busy) leaves the record `Removing` and is begun again
///   at the next turn; a delete the store refused leaves it `Removing` until the store has said
///   whether the password is there (`PasswordThere`). Neither refusal is taken for a password
///   kept: the record says `Kept` only on the store's word.
/// - **A pending add a start found** (`Keeping`, no add of this run's): the store is asked once
///   whether its password is kept.
pub(crate) fn advance_connectors(
    connectors: &mut ConnectorsV1,
    on_disk: &ConnectorsV1,
    write_refused: bool,
    rows: &mut ConnectorRows,
    door: &ConnectorDoor,
) -> Moved {
    let mut moved = Moved::default();
    if let Some(add) = rows.add.take() {
        let on_file = state_on_disk(on_disk, &add.id);
        rows.add = match add.stage {
            AddStage::Writing(secret) => {
                if on_file == Some(MailAccountStateV1::Keeping) {
                    let started = match (record_of(connectors, &add.id), secret) {
                        (
                            Some(ConnectorRecord::Mail(record)),
                            PendingSecret::Password(password),
                        ) => door.begin_keep(record, password).is_ok(),
                        (
                            Some(ConnectorRecord::Calendar(record)),
                            PendingSecret::Address(address),
                        ) => door.begin_calendar_keep(record, address).is_ok(),
                        // A record gone, or of the other list: the secret is dropped (and
                        // overwritten) unkept.
                        _ => false,
                    };
                    if started {
                        Some(AddUnderWay {
                            stage: AddStage::Keeping,
                            ..add
                        })
                    } else {
                        moved.records_changed |= drop_record(connectors, &add.id);
                        rows.add_refused = Some((add.kind, AddRefusal::NotKept));
                        None
                    }
                } else if write_refused {
                    drop(secret);
                    moved.records_changed |= drop_record(connectors, &add.id);
                    rows.add_refused = Some((add.kind, AddRefusal::NotWritten));
                    None
                } else {
                    Some(AddUnderWay {
                        stage: AddStage::Writing(secret),
                        ..add
                    })
                }
            }
            AddStage::Keeping => Some(add),
            AddStage::Finishing => {
                if on_file == Some(MailAccountStateV1::Kept) || write_refused {
                    moved.form_done = Some(add.window);
                    moved.done_kind = Some(add.kind);
                    None
                } else {
                    Some(add)
                }
            }
        };
    }
    let add_id = rows.add.as_ref().map(|add| add.id.clone());
    let standing: Vec<(String, MailAccountStateV1)> = every_record(connectors)
        .map(|record| (record.record_id().to_owned(), record.record_state()))
        .collect();
    for (id, state) in standing {
        if Some(&id) == add_id.as_ref()
            || rows
                .notes
                .get(&id)
                .is_some_and(|note| note.is_out() || *note == AccountNote::Unfinished)
        {
            continue;
        }
        let on_file = state_on_disk(on_disk, &id);
        match state {
            MailAccountStateV1::Removing if on_file == Some(MailAccountStateV1::Removing) => {
                let Some(record) = record_of(connectors, &id) else {
                    continue;
                };
                let note = if rows.unconfirmed.contains(&id) {
                    if door.begin_check(record) {
                        rows.unconfirmed.remove(&id);
                        AccountNote::Checking
                    } else {
                        AccountNote::NotRemoved
                    }
                } else if door.begin_remove(record) {
                    AccountNote::Removing
                } else {
                    AccountNote::NotRemoved
                };
                rows.notes.insert(id, note);
            }
            MailAccountStateV1::Removing if write_refused => {
                if let Some(state) = state_mut(connectors, &id) {
                    *state = on_file.unwrap_or(MailAccountStateV1::Kept);
                }
                moved.records_changed = true;
                rows.notes.insert(id, AccountNote::NotRemoved);
            }
            MailAccountStateV1::Keeping
                if on_file == Some(MailAccountStateV1::Keeping) && !rows.asked.contains(&id) =>
            {
                if record_of(connectors, &id).is_some_and(|record| door.begin_check(record)) {
                    rows.asked.insert(id.clone());
                    rows.notes.insert(id, AccountNote::Checking);
                }
            }
            _ => {}
        }
    }
    moved
}

/// **Queue `answer` on `answers` and wake the window.**
fn queue_answer(
    answers: &Mutex<Vec<ConnectorAnswer>>,
    wake: &(dyn Fn() + Send + Sync),
    answer: ConnectorAnswer,
) {
    answers
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(answer);
    wake();
}

/// **The answer an errand's outcome makes**: [`ConnectorAnswer::Lost`] for an errand whose worker
/// panicked ([`MailError::Panicked`]), whatever the errand was — what it did is not known —
/// and `answer_of`'s answer otherwise.
fn settled(
    id: String,
    outcome: Result<MailAnswer, MailError>,
    answer_of: impl FnOnce(Result<MailAnswer, MailError>) -> ConnectorAnswer,
) -> ConnectorAnswer {
    match outcome {
        Err(MailError::Panicked) => ConnectorAnswer::Lost { id },
        outcome => answer_of(outcome),
    }
}

/// **A calendar errand's answer**, on [`settled`]'s terms.
fn calendar_settled(
    id: String,
    outcome: Result<CalendarAnswer, CalendarError>,
    answer_of: impl FnOnce(Result<CalendarAnswer, CalendarError>) -> ConnectorAnswer,
) -> ConnectorAnswer {
    match outcome {
        Err(CalendarError::Panicked) => ConnectorAnswer::Lost { id },
        outcome => answer_of(outcome),
    }
}

/// **The page's door**: the mail door and the calendar door the errands run on, the queue their
/// answers wait in, and the wake that tells the window there is one.
pub(crate) struct ConnectorDoor {
    errands: MailErrands,
    calendars: CalendarErrands,
    answers: Arc<Mutex<Vec<ConnectorAnswer>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl ConnectorDoor {
    /// A door over `errands` and `calendars`, waking the window with `wake` when an answer is
    /// queued.
    pub(crate) fn new(
        errands: MailErrands,
        calendars: CalendarErrands,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self {
            errands,
            calendars,
            answers: Arc::new(Mutex::new(Vec::new())),
            wake: Arc::new(wake),
        }
    }

    /// **The calendar door**, for the calendar tools (plan ticket 27): the same door the page's
    /// errands run on, so a read and a removal of one calendar share its held feeds.
    #[allow(
        dead_code,
        reason = "T-05-CONNECTOR-TOOLS until 2027-01-31: the calendar tools (0.5.0 plan ticket 27) reach `calendar_events_between` through this door"
    )]
    pub(crate) fn calendar_errands(&self) -> &CalendarErrands {
        &self.calendars
    }

    /// One calendar errand for `account`, on [`Self::begin`]'s terms.
    fn begin_calendar(
        &self,
        account: CalendarAccount,
        errand: CalendarErrand,
        answer_of: impl FnOnce(Result<CalendarAnswer, CalendarError>) -> ConnectorAnswer
        + Send
        + 'static,
    ) -> Result<(), CalendarNotStarted> {
        let answers = Arc::clone(&self.answers);
        let wake = Arc::clone(&self.wake);
        let id = account.id.clone();
        self.calendars
            .begin_calendar_errand(account, errand, move |outcome| {
                queue_answer(&answers, &*wake, calendar_settled(id, outcome, answer_of));
            })
    }

    /// **Keep `address` for the calendar `record`** ([`ConnectorAnswer::Kept`] or
    /// [`ConnectorAnswer::NotKept`]), on [`Self::begin_keep`]'s terms.
    ///
    /// # Errors
    ///
    /// The door's refusal to start the errand, after which nothing is kept.
    pub(crate) fn begin_calendar_keep(
        &self,
        record: &CalendarAccountV1,
        address: CalendarAddress,
    ) -> Result<(), CalendarNotStarted> {
        let id = record.id.clone();
        let Some(account) = calendar_account_of(record) else {
            self.answer_now(ConnectorAnswer::NotKept { id });
            return Ok(());
        };
        self.begin_calendar(
            account,
            CalendarErrand::KeepAddress { address },
            move |outcome| match outcome {
                Ok(_) => ConnectorAnswer::Kept { id },
                Err(_) => ConnectorAnswer::NotKept { id },
            },
        )
    }

    /// **Fetch the calendar `record`'s feed and read it** ([`ConnectorAnswer::CalendarTested`]).
    ///
    /// # Errors
    ///
    /// The door's refusal to start the errand.
    pub(crate) fn begin_calendar_test(
        &self,
        record: &CalendarAccountV1,
    ) -> Result<(), CalendarNotStarted> {
        let (id, generation) = (record.id.clone(), record.generation);
        let Some(account) = calendar_account_of(record) else {
            self.answer_now(ConnectorAnswer::CalendarTested {
                id,
                generation,
                outcome: CalendarTestOutcome::Refused,
            });
            return Ok(());
        };
        self.begin_calendar(account, CalendarErrand::Test, move |outcome| {
            ConnectorAnswer::CalendarTested {
                id,
                generation,
                outcome: CalendarTestOutcome::of(&outcome),
            }
        })
    }

    /// **Delete `record`'s secret, then hand its id back** to be removed
    /// ([`ConnectorAnswer::Removed`]), or say the delete was refused
    /// ([`ConnectorAnswer::NotRemoved`]). Whether the door began it.
    fn begin_remove(&self, record: ConnectorRecord<'_>) -> bool {
        match record {
            ConnectorRecord::Mail(record) => self.begin_password_remove(record).is_ok(),
            ConnectorRecord::Calendar(record) => {
                let id = record.id.clone();
                let Some(account) = calendar_account_of(record) else {
                    self.answer_now(ConnectorAnswer::NotRemoved { id });
                    return true;
                };
                self.begin_calendar(account, CalendarErrand::ForgetAddress, move |outcome| {
                    match outcome {
                        Ok(_) => ConnectorAnswer::Removed { id },
                        Err(_) => ConnectorAnswer::NotRemoved { id },
                    }
                })
                .is_ok()
            }
        }
    }

    /// **Ask the store whether `record`'s secret is kept** ([`ConnectorAnswer::PasswordThere`]);
    /// a store that does not answer is [`ConnectorAnswer::Lost`]'s case. Whether the door began
    /// it.
    fn begin_check(&self, record: ConnectorRecord<'_>) -> bool {
        match record {
            ConnectorRecord::Mail(record) => self.begin_password_check(record).is_ok(),
            ConnectorRecord::Calendar(record) => {
                let id = record.id.clone();
                let Some(account) = calendar_account_of(record) else {
                    self.answer_now(ConnectorAnswer::PasswordThere { id, there: false });
                    return true;
                };
                self.begin_calendar(account, CalendarErrand::HasAddress, move |outcome| {
                    match outcome {
                        Ok(CalendarAnswer::AddressThere(there)) => {
                            ConnectorAnswer::PasswordThere { id, there }
                        }
                        _ => ConnectorAnswer::Lost { id },
                    }
                })
                .is_ok()
            }
        }
    }

    /// One errand for `account`, its outcome turned into an answer by `answer_of` on the worker;
    /// a worker that panics answers [`ConnectorAnswer::Lost`] ([`settled`]).
    fn begin(
        &self,
        account: MailAccount,
        errand: MailErrand,
        answer_of: impl FnOnce(Result<MailAnswer, MailError>) -> ConnectorAnswer + Send + 'static,
    ) -> Result<(), MailNotStarted> {
        let answers = Arc::clone(&self.answers);
        let wake = Arc::clone(&self.wake);
        let id = account.account.id.clone();
        self.errands
            .begin_mail_errand(account, errand, move |outcome| {
                queue_answer(&answers, &*wake, settled(id, outcome, answer_of));
            })
    }

    /// **Keep `password` for `record`** ([`ConnectorAnswer::Kept`] or
    /// [`ConnectorAnswer::NotKept`]). The password moves into the errand; the worker drops it,
    /// overwritten, after the store.
    ///
    /// # Errors
    ///
    /// The door's refusal to start the errand, after which nothing is kept.
    pub(crate) fn begin_keep(
        &self,
        record: &MailAccountV1,
        password: MailSecret,
    ) -> Result<(), MailNotStarted> {
        let id = record.id.clone();
        let Some(account) = mail_account_of(record) else {
            self.answer_now(ConnectorAnswer::NotKept { id });
            return Ok(());
        };
        self.begin(
            account,
            MailErrand::KeepPassword { password },
            move |outcome| match outcome {
                Ok(_) => ConnectorAnswer::Kept { id },
                Err(_) => ConnectorAnswer::NotKept { id },
            },
        )
    }

    /// **Delete the mail account `record`'s password, then hand its id back** to be removed
    /// ([`ConnectorAnswer::Removed`]), or say the delete was refused
    /// ([`ConnectorAnswer::NotRemoved`]).
    ///
    /// # Errors
    ///
    /// The door's refusal to start the errand, after which nothing is deleted.
    fn begin_password_remove(&self, record: &MailAccountV1) -> Result<(), MailNotStarted> {
        let id = record.id.clone();
        let Some(account) = mail_account_of(record) else {
            self.answer_now(ConnectorAnswer::NotRemoved { id });
            return Ok(());
        };
        self.begin(
            account,
            MailErrand::ForgetPassword,
            move |outcome| match outcome {
                Ok(_) => ConnectorAnswer::Removed { id },
                Err(_) => ConnectorAnswer::NotRemoved { id },
            },
        )
    }

    /// **Ask the store whether the mail account `record`'s password is kept**
    /// ([`ConnectorAnswer::PasswordThere`]); a store that does not answer is
    /// [`ConnectorAnswer::Lost`]'s case, the record left pending.
    ///
    /// # Errors
    ///
    /// The door's refusal to start the errand.
    fn begin_password_check(&self, record: &MailAccountV1) -> Result<(), MailNotStarted> {
        let id = record.id.clone();
        let Some(account) = mail_account_of(record) else {
            self.answer_now(ConnectorAnswer::PasswordThere { id, there: false });
            return Ok(());
        };
        self.begin(
            account,
            MailErrand::HasPassword,
            move |outcome| match outcome {
                Ok(MailAnswer::PasswordThere(there)) => {
                    ConnectorAnswer::PasswordThere { id, there }
                }
                _ => ConnectorAnswer::Lost { id },
            },
        )
    }

    /// **Log in to `record`'s two servers and say how it went** ([`ConnectorAnswer::Tested`]).
    ///
    /// # Errors
    ///
    /// The door's refusal to start the errand.
    pub(crate) fn begin_test(&self, record: &MailAccountV1) -> Result<(), MailNotStarted> {
        let (id, generation) = (record.id.clone(), record.generation);
        let Some(account) = mail_account_of(record) else {
            self.answer_now(ConnectorAnswer::Tested {
                id,
                generation,
                outcome: MailTestOutcome::Refused,
            });
            return Ok(());
        };
        self.begin(account, MailErrand::Connect, move |outcome| {
            ConnectorAnswer::Tested {
                id,
                generation,
                outcome: MailTestOutcome::of(&outcome),
            }
        })
    }

    /// An answer that needs no errand, queued and woken as an errand's is.
    fn answer_now(&self, answer: ConnectorAnswer) {
        queue_answer(&self.answers, &*self.wake, answer);
    }

    /// **Wake the window for a turn of the page's** with no answer queued: a removal still
    /// `Removing` whose delete was not begun, pressed again, is begun at that turn
    /// ([`advance_connectors`]).
    pub(crate) fn ask_for_a_turn(&self) {
        (self.wake)();
    }

    /// **Every answer queued so far**, oldest first.
    pub(crate) fn take_answers(&self) -> Vec<ConnectorAnswer> {
        std::mem::take(
            &mut *self
                .answers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
        )
    }
}

/// **What one turn of the page's did**: whether the page shows anything new, and the window
/// whose form an added account closes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Turned {
    /// The records, a row's note or the form's line changed.
    pub redraw: bool,
    /// The window whose form an added account closes.
    pub form_done: Option<winit::window::WindowId>,
    /// Which of its forms that is.
    pub done_kind: Option<ConnectorKind>,
}

/// **The page's whole turn over the application's settings**: every answer queued adopted, then
/// every account moved on what the file holds ([`advance_connectors`]), and the records stored
/// when they changed. Nothing without the product's door.
pub(crate) fn connectors_turn(
    store: &mut crate::persist::SettingsStore,
    rows: &mut ConnectorRows,
) -> Turned {
    let Some(door) = connector_door() else {
        return Turned::default();
    };
    let shown = (rows.notes.clone(), rows.add.is_some(), rows.add_refused);
    let mut settings = store.loaded().clone();
    let mut changed = false;
    let mut form_done = None;
    for answer in door.take_answers() {
        let moved = adopt_connector_answer(&mut settings.connectors, rows, answer);
        changed |= moved.records_changed;
        form_done = form_done.or(moved.form_done);
    }
    let on_disk = store.on_disk().connectors.clone();
    let moved = advance_connectors(
        &mut settings.connectors,
        &on_disk,
        store.write_refused(),
        rows,
        door,
    );
    changed |= moved.records_changed;
    if changed {
        store.store(settings);
    }
    let form_done = form_done.or(moved.form_done);
    Turned {
        redraw: changed
            || form_done.is_some()
            || shown != (rows.notes.clone(), rows.add.is_some(), rows.add_refused),
        form_done,
        done_kind: moved.done_kind,
    }
}

/// **Whether the record `id` stands as `Removing`**, in either list.
#[must_use]
pub(crate) fn is_removing(connectors: &ConnectorsV1, id: &str) -> bool {
    state_on_disk(connectors, id) == Some(MailAccountStateV1::Removing)
}

/// The product's door, installed once at startup ([`install_connector_door`]).
static CONNECTOR_DOOR: OnceLock<ConnectorDoor> = OnceLock::new();

/// **Install the product's door**, once, at startup: the mail door over this account's secret
/// store and the wake that puts its answers on the loop. A window built for a test installs none,
/// so no test reaches the person's secret store through the page.
pub(crate) fn install_connector_door(door: ConnectorDoor) {
    let _ = CONNECTOR_DOOR.set(door);
}

/// The product's door, if this process installed one.
pub(crate) fn connector_door() -> Option<&'static ConnectorDoor> {
    CONNECTOR_DOOR.get()
}

#[cfg(test)]
#[path = "connector_accounts_tests.rs"]
mod tests;
