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
//! - **Add** keeps the pasted password first, through the mail door's
//!   [`MailErrand::KeepPassword`] on its `folio-mail` worker, and the record is written only after
//!   the store has answered: there is never a record whose password was not kept. The password is
//!   moved out of the page's field into a [`MailSecret`] (the field is left empty, its bytes not
//!   copied), and the secret is overwritten when the worker drops it after the store.
//! - **Remove** deletes the secret first ([`MailErrand::ForgetPassword`]) and the record only after
//!   the delete has answered: a refused delete leaves the record, and its row says so — a record
//!   is never removed while its secret may still be kept.
//! - **Test** runs [`MailErrand::Connect`], the login every other errand takes, on both servers,
//!   and says one of four words ([`MailTestOutcome`]). No server's words reach the page.
//!
//! Every errand's answer is queued here and the window is woken ([`ConnectorDoor`]); the window
//! adopts the answers on its own turn ([`adopt_connector_answer`]).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use bt_persist::{ConnectorsV1, MailAccountV1, MailSecurityV1, MailServerV1};
use bt_platform::secret_store::{SecretError, SecretKey, SecretKind};
use bt_platform::tls::TlsError;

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
            | MailError::SecretStore(_) => Self::Refused,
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
}

impl DraftRefusal {
    /// The field the refusal is about.
    #[must_use]
    pub(crate) fn field(self) -> MailField {
        match self {
            Self::Missing(field) | Self::NotHostAndPort(field) => field,
        }
    }

    /// The sentence the field's row says in place of its own.
    #[must_use]
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Missing(_) => Text::MailRefusalMissing.text(),
            Self::NotHostAndPort(_) => Text::MailRefusalHostPort.text(),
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

/// `host:port`, a port from 1 to 65535; the host without brackets for an IPv6 literal.
fn host_and_port(text: &str) -> Option<(String, u16)> {
    let text = text.trim();
    let (host, port) = text.rsplit_once(':')?;
    let host = host
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(host);
    let port: u16 = port.parse().ok().filter(|port| *port > 0)?;
    (!host.is_empty() && !host.contains(char::is_whitespace)).then(|| (host.to_owned(), port))
}

/// **The record the form makes**, under the id `m<number>` and generation 1 — or the first field
/// that refuses, top to bottom.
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
    })
}

/// **The number the next account takes**: one past every number handed out, so an id never names
/// a second account.
#[must_use]
pub(crate) fn next_account_number(connectors: &ConnectorsV1) -> u64 {
    connectors.minted.saturating_add(1)
}

/// **What came back from one errand of the page's**, for the window to adopt.
#[derive(Debug)]
pub(crate) enum ConnectorAnswer {
    /// The password was kept: the record may be written now.
    Kept(MailAccountV1),
    /// The store did not keep the password: no record is written.
    NotKept,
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
    /// A test's word.
    Tested {
        /// The account's id.
        id: String,
        /// The record's generation the test ran on.
        generation: u64,
        /// The word.
        outcome: MailTestOutcome,
    },
}

/// **What a row says under its address**, beside what Test last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AccountNote {
    /// A test is out.
    Testing,
    /// What the last test said.
    Tested(MailTestOutcome),
    /// A removal is out.
    Removing,
    /// The store refused to delete the password, so the account stays.
    NotRemoved,
}

impl AccountNote {
    /// Whether an errand of the account's is out: its verbs answer nothing until it is back.
    #[must_use]
    pub(crate) fn is_out(self) -> bool {
        matches!(self, Self::Testing | Self::Removing)
    }

    /// The note, in the window's language.
    #[must_use]
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Testing => Text::MailNoteTesting.text(),
            Self::Tested(outcome) => outcome.text(),
            Self::Removing => Text::MailNoteRemoving.text(),
            Self::NotRemoved => Text::MailNoteNotRemoved.text(),
        }
    }
}

/// **The page's state between a press and its answer**, held by the application (every window's
/// page shows the same accounts).
#[derive(Debug, Default)]
pub(crate) struct ConnectorRows {
    /// Each account's note, by id.
    pub notes: BTreeMap<String, AccountNote>,
    /// Whether an add is out: a second one waits for it, so two adds never take one number.
    pub keeping: bool,
    /// Whether the last add's password was not kept: the form's password row says so.
    pub keep_refused: bool,
    /// **Which window's form asked for the add that is out**: its form is the one an added
    /// account closes.
    pub asked_by: Option<winit::window::WindowId>,
}

/// **What adopting one answer did.**
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Adopted {
    /// The records changed, so `settings.json` is owed a write.
    pub records_changed: bool,
    /// An add has ended in a record: the form that asked is done.
    pub added: bool,
    /// The window whose form asked for that add, if one did.
    pub asked_by: Option<winit::window::WindowId>,
}

/// **Adopt one answer** into the records and the rows.
///
/// - `Kept`: the record is appended and its number marked handed out.
/// - `Removed`: the record goes, and its note.
/// - `NotRemoved`: the record stays, and its row says so.
/// - `Tested`: the row says the word, if the record still stands at that generation.
pub(crate) fn adopt_connector_answer(
    connectors: &mut ConnectorsV1,
    rows: &mut ConnectorRows,
    answer: ConnectorAnswer,
) -> Adopted {
    match answer {
        ConnectorAnswer::Kept(record) => {
            rows.keeping = false;
            rows.keep_refused = false;
            let number = record
                .id
                .strip_prefix('m')
                .and_then(|number| number.parse::<u64>().ok())
                .unwrap_or(connectors.minted);
            connectors.minted = connectors.minted.max(number);
            connectors.mail.retain(|kept| kept.id != record.id);
            connectors.mail.push(record);
            Adopted {
                records_changed: true,
                added: true,
                asked_by: rows.asked_by.take(),
            }
        }
        ConnectorAnswer::NotKept => {
            rows.keeping = false;
            rows.keep_refused = true;
            rows.asked_by = None;
            Adopted::default()
        }
        ConnectorAnswer::Removed { id } => {
            rows.notes.remove(&id);
            let before = connectors.mail.len();
            connectors.mail.retain(|record| record.id != id);
            Adopted {
                records_changed: connectors.mail.len() != before,
                ..Adopted::default()
            }
        }
        ConnectorAnswer::NotRemoved { id } => {
            if connectors.mail.iter().any(|record| record.id == id) {
                rows.notes.insert(id, AccountNote::NotRemoved);
            }
            Adopted::default()
        }
        ConnectorAnswer::Tested {
            id,
            generation,
            outcome,
        } => {
            if connectors
                .mail
                .iter()
                .any(|record| record.id == id && record.generation == generation)
                && rows.notes.get(&id) == Some(&AccountNote::Testing)
            {
                rows.notes.insert(id, AccountNote::Tested(outcome));
            }
            Adopted::default()
        }
    }
}

/// **The page's door**: the mail door the errands run on, the queue their answers wait in, and
/// the wake that tells the window there is one.
pub(crate) struct ConnectorDoor {
    errands: MailErrands,
    answers: Arc<Mutex<Vec<ConnectorAnswer>>>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl ConnectorDoor {
    /// A door over `errands`, waking the window with `wake` when an answer is queued.
    pub(crate) fn new(errands: MailErrands, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            errands,
            answers: Arc::new(Mutex::new(Vec::new())),
            wake: Arc::new(wake),
        }
    }

    /// One errand for `account`, its outcome turned into an answer by `answer_of` on the worker.
    fn begin(
        &self,
        account: MailAccount,
        errand: MailErrand,
        answer_of: impl FnOnce(Result<MailAnswer, MailError>) -> ConnectorAnswer + Send + 'static,
    ) -> Result<(), MailNotStarted> {
        let answers = Arc::clone(&self.answers);
        let wake = Arc::clone(&self.wake);
        self.errands
            .begin_mail_errand(account, errand, move |outcome| {
                let answer = answer_of(outcome);
                answers
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push(answer);
                wake();
            })
    }

    /// **Keep `password` for `record`, then hand the record back** to be written
    /// ([`ConnectorAnswer::Kept`]). The password moves into the errand; the worker drops it,
    /// overwritten, after the store.
    ///
    /// # Errors
    ///
    /// The door's refusal to start the errand, after which nothing is kept.
    pub(crate) fn begin_keep(
        &self,
        record: MailAccountV1,
        password: MailSecret,
    ) -> Result<(), MailNotStarted> {
        let Some(account) = mail_account_of(&record) else {
            self.answer_now(ConnectorAnswer::NotKept);
            return Ok(());
        };
        self.begin(
            account,
            MailErrand::KeepPassword { password },
            move |outcome| match outcome {
                Ok(_) => ConnectorAnswer::Kept(record),
                Err(_) => ConnectorAnswer::NotKept,
            },
        )
    }

    /// **Delete `record`'s password, then hand its id back** to be removed
    /// ([`ConnectorAnswer::Removed`]), or say the delete was refused
    /// ([`ConnectorAnswer::NotRemoved`]).
    ///
    /// # Errors
    ///
    /// The door's refusal to start the errand, after which nothing is deleted.
    pub(crate) fn begin_remove(&self, record: &MailAccountV1) -> Result<(), MailNotStarted> {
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
        self.answers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(answer);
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
