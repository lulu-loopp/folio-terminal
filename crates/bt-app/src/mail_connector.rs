//! **Mail over IMAP and SMTP with an app password** (0.5.0 T-05-MAIL-CLIENTS, plan ticket 12;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §6.1, revision (l)).
//!
//! The mail connector's engine: an IMAP client that reads (the mailboxes, a search, a
//! message), an SMTP client that sends one frozen message per session, the plain mail
//! model both speak, and the worker they run on. No window, no tool: the tools that call
//! it (`mail_search`, `mail_read`, `mail_send`, `mail_reply`) are plan ticket 27's, the
//! Settings row that pastes an app password is V9b's. The caller names an account
//! ([`MailAccount`]) and the key its app password is kept under; the errand's worker
//! fetches the password from the secret store (`bt_platform::secret_store`, ticket 11) and
//! builds the [`MailCredentials`] it logs in with, and no caller ever holds them. The
//! errands that write the store are [`MailErrand::KeepPassword`], the pasted password kept
//! under the account's key, and [`MailErrand::ForgetPassword`], the password deleted when the
//! account is removed (Settings ▸ Connectors, 0.5.0 T-05-CONNECTOR-ACCOUNTS, is their caller).
//!
//! # What it promises
//!
//! - **Never a credential in the clear.** Both protocols run over [`bt_platform::tls`]:
//!   implicit TLS (IMAP 993, SMTP 465) or an upgrade (`STARTTLS`, IMAP 143, SMTP 587)
//!   whose plaintext dialogue sends nothing but the greeting's answer, the capability
//!   question and `STARTTLS`. A server that offers no `STARTTLS` on that road is refused
//!   there ([`MailError::NoTls`]), and the capabilities a server claimed before TLS are
//!   thrown away after it: a login is chosen from what the server says under TLS.
//! - **Read-only reading.** IMAP opens a mailbox with `EXAMINE` (the read-only `SELECT`),
//!   fetches with `BODY.PEEK` (no `\Seen` flag set), and has no `STORE`, `EXPUNGE`,
//!   `COPY`, `MOVE` or `DELETE`. Its one write is `APPEND` of the message just sent to a
//!   Sent folder, where the provider files no copy of its own (MCN §6.1).
//! - **A send runs the frozen record and nothing else.** The only road to SMTP `DATA` is
//!   [`writer::SendRecord`], made before the card is shown (MCN §5, *Frozen on the card*):
//!   the account and its generation, the envelope and the whole message as it will be
//!   sent. At the effect the record is checked against the account the send is made with,
//!   and a difference refuses the send before `MAIL FROM`.
//! - **Bounded.** Every server line has a ceiling ([`LINE_CEILING`]), every IMAP literal
//!   one ([`LITERAL_CEILING`]) checked before a byte of it is read, every response one
//!   ([`RESPONSE_CEILING`]), a fetched message one ([`MESSAGE_CEILING`]), a search one
//!   ([`SEARCH_CEILING`]), and the worker count one ([`ERRANDS_CEILING`]).
//! - **No secret in a log line or an error.** A server's words reach an error or the
//!   diagnostics line only through [`wire::Redactor`], which takes out the app password,
//!   the login and their base64 forms; no command line is ever logged.
//! - **The protocol's own end is the session's end.** On macOS a TLS stream that ends
//!   reads `Ok(0)` with or without `close_notify` (`bt_platform::tls`, "Closed in order"),
//!   so an answer is complete only when its protocol says so — IMAP's tagged completion,
//!   SMTP's final reply line — and an end of stream before that is [`MailError::Cut`].
//!
//! # Where it runs
//!
//! [`MailErrands::begin_mail_errand`] is the door: it starts one `folio-mail` worker per
//! errand (at most [`ERRANDS_CEILING`] at once) and returns at once; the worker opens its
//! sockets and the secret store with the `WorkerCtx` it is lent, runs the errand, writes one
//! line to the
//! diagnostics log, and hands the outcome to the caller's answer, once. The window waits
//! on nothing here (`window_waits.tsv`, `# completions`).
#![allow(
    dead_code,
    reason = "T-05-CONNECTOR-TOOLS until 2027-01-31: the mail tools (0.5.0 plan ticket 27) are the first callers of this door and readers of its answers"
)]

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use bt_platform::admission::WorkerCtx;
use bt_platform::secret_store::{SecretError, SecretKey, SecretStore, SecretValue};
use bt_platform::tls::{TlsError, TlsTimeouts, TlsTrust};

#[path = "mail_imap.rs"]
mod imap;
#[path = "mail_model.rs"]
pub(crate) mod model;
#[path = "mail_smtp.rs"]
mod smtp;
#[path = "mail_wire.rs"]
mod wire;
#[path = "mail_writer.rs"]
pub(crate) mod writer;

#[cfg(test)]
#[path = "mail_connector_tests.rs"]
mod tests;

/// **The longest server line** read outside a search's result: a status line, a
/// capability list, one `LIST` entry, an SMTP reply line.
pub(crate) const LINE_CEILING: usize = 64 * 1024;

/// **The longest IMAP literal** a server may announce. Checked on the announcement, before
/// a byte of it is read or a buffer is sized for it.
pub(crate) const LITERAL_CEILING: u64 = 8 * 1024 * 1024;

/// **The most one command's response may carry** in all, untagged lines and literals
/// together.
pub(crate) const RESPONSE_CEILING: usize = 24 * 1024 * 1024;

/// **The most of one message a read fetches** (`BODY.PEEK[]<0.n>`): what is past it is
/// not fetched, and the message says it was cut ([`model::MailMessage::truncated`]).
pub(crate) const MESSAGE_CEILING: u32 = 4 * 1024 * 1024;

/// **The most of each found message a search fetches**: enough for its headers and the
/// first lines of its text, which is what a summary shows.
pub(crate) const SUMMARY_PEEK: u32 = 16 * 1024;

/// **The most messages one search answers**, the newest first.
pub(crate) const SEARCH_CEILING: usize = 100;

/// **The longest `* SEARCH` line**: a mailbox's every UID, as many as fit.
pub(crate) const SEARCH_LINE_CEILING: usize = 4 * 1024 * 1024;

/// **The most mailboxes a `LIST` answers.**
pub(crate) const MAILBOX_CEILING: usize = 2000;

/// **The most errands out at once.** One more is refused at the door.
pub(crate) const ERRANDS_CEILING: usize = 4;

/// **How a server is reached**: TLS from the first byte, or a plaintext greeting and
/// `STARTTLS`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MailSecurity {
    /// IMAP 993, SMTP 465.
    Implicit,
    /// IMAP 143, SMTP 587: `STARTTLS` before anything else.
    StartTls,
}

/// **One server of an account.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailServer {
    /// The host's name, which the certificate is checked against.
    pub host: String,
    /// The port.
    pub port: u16,
    /// How the port speaks TLS.
    pub security: MailSecurity,
}

/// **Which account, and which of its lives**: the non-secret id the grant and the card
/// name (MCN §5), and the generation that changes whenever the account's password or
/// servers are replaced. A frozen send names both, and a send under another generation
/// is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailAccountKey {
    /// The account's id: never a secret, never the password.
    pub id: String,
    /// The account's generation.
    pub generation: u64,
}

/// **An app password**, held as bytes that are overwritten when it goes, printed by
/// nothing: its `Debug` says what it is, never what it holds.
pub(crate) struct MailSecret(Vec<u8>);

impl MailSecret {
    /// The password as it was pasted.
    pub(crate) fn from_pasted(text: String) -> Self {
        Self(text.into_bytes())
    }

    /// **The password the secret store kept**, if it is text — as every pasted one is.
    fn from_kept(value: &SecretValue) -> Option<Self> {
        let text = std::str::from_utf8(value.bytes()).ok()?;
        Some(Self(text.as_bytes().to_vec()))
    }

    /// The password, for the one place it is sent: a login under TLS.
    pub(crate) fn reveal_for_login(&self) -> &str {
        // Built from text and never changed.
        std::str::from_utf8(&self.0).unwrap_or_default()
    }

    /// The password as the secret store keeps it.
    fn to_kept(&self) -> SecretValue {
        SecretValue::new(self.0.clone())
    }
}

impl fmt::Debug for MailSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MailSecret(<app password>)")
    }
}

impl Drop for MailSecret {
    fn drop(&mut self) {
        // Overwritten before the allocation goes back, and the zeros handed to `black_box` so
        // the write is not dropped as one nobody reads. A courtesy to the memory, not a
        // boundary: this crate has no `unsafe` for a volatile write, and a copy the system
        // made while sending is out of its reach.
        // The whole allocation, its spare room included: a pasted password arrives in the
        // buffer a masked field held, which is larger than the password.
        let room = self.0.capacity();
        self.0.clear();
        self.0.extend(std::iter::repeat_n(0, room));
        std::hint::black_box(&self.0);
    }
}

/// **What the caller names**: the account, its login, the key its app password is kept
/// under in the secret store, and its two servers. Nothing secret: the password itself is
/// fetched on the errand's worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailAccount {
    /// The account the card and the grant name.
    pub account: MailAccountKey,
    /// The login: the mail address, for every provider this road serves.
    pub login: String,
    /// Where the account's app password is kept.
    pub password_key: SecretKey,
    /// Where mail is read.
    pub imap: MailServer,
    /// Where mail is sent.
    pub smtp: MailServer,
}

/// **What a session logs in with**: the account, and the app password the worker fetched
/// for it. Made only on the errand's worker ([`MailCredentials::fetched_for`]).
#[derive(Debug)]
pub(crate) struct MailCredentials {
    /// The account the card and the grant name.
    pub account: MailAccountKey,
    /// The login: the mail address, for every provider this road serves.
    pub login: String,
    /// The app password.
    pub password: MailSecret,
    /// Where mail is read.
    pub imap: MailServer,
    /// Where mail is sent.
    pub smtp: MailServer,
}

impl MailCredentials {
    /// **The credentials of `account`**, its app password fetched from `secrets` under the
    /// account's key.
    ///
    /// # Errors
    ///
    /// [`MailError::NoPassword`] when none is kept, [`MailError::PasswordNotText`] when what is
    /// kept is not text, or the store's own refusal ([`MailError::SecretStore`]).
    fn fetched_for(
        worker: &WorkerCtx,
        secrets: &SecretStore,
        account: &MailAccount,
    ) -> Result<Self, MailError> {
        let kept = secrets
            .fetch_secret(worker, &account.password_key)
            .map_err(MailError::SecretStore)?
            .ok_or(MailError::NoPassword)?;
        let password = MailSecret::from_kept(&kept).ok_or(MailError::PasswordNotText)?;
        Ok(Self {
            account: account.account.clone(),
            login: account.login.clone(),
            password,
            imap: account.imap.clone(),
            smtp: account.smtp.clone(),
        })
    }
}

/// **A search**, in fields rather than IMAP's grammar: each is a condition, and all of
/// them must hold. Empty, it finds every message.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MailQuery {
    /// Words in the sender's header.
    pub from: Option<String>,
    /// Words in a recipient's header.
    pub to: Option<String>,
    /// Words in the subject.
    pub subject: Option<String>,
    /// Words anywhere in the message.
    pub text: Option<String>,
    /// Received on or after this day.
    pub since: Option<MailDay>,
    /// Received before this day.
    pub before: Option<MailDay>,
    /// Only messages not yet read.
    pub unseen: bool,
}

/// **A calendar day**, as IMAP's search dates are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct MailDay {
    /// The year.
    pub year: u16,
    /// 1–12.
    pub month: u8,
    /// 1–31.
    pub day: u8,
}

/// **One thing to do with an account.**
#[derive(Debug)]
pub(crate) enum MailErrand {
    /// The account's mailboxes.
    Mailboxes,
    /// The newest messages of `mailbox` (a name as [`imap::Mailbox::name`] gives it) that
    /// match `query`, at most `limit` (and at most [`SEARCH_CEILING`]).
    Search {
        /// The mailbox.
        mailbox: String,
        /// The conditions.
        query: MailQuery,
        /// How many.
        limit: usize,
    },
    /// One message of `mailbox`, by its UID.
    Read {
        /// The mailbox.
        mailbox: String,
        /// The message's UID.
        uid: u32,
    },
    /// **Send the frozen message**, and append it to `sent_copy` over IMAP when that
    /// names a mailbox (a provider whose SMTP server files no copy of its own).
    Send {
        /// What the card showed and what runs.
        record: writer::SendRecord,
        /// The Sent mailbox to file a copy in, if any.
        sent_copy: Option<String>,
    },
    /// **Keep `password` in the secret store under the account's key**, replacing what was
    /// kept there: the pasted app password, before any other errand can log in with it.
    KeepPassword {
        /// The app password as it was pasted.
        password: MailSecret,
    },
    /// **Delete the password kept under the account's key**: the account is being removed.
    ForgetPassword,
    /// **Whether a password is kept under the account's key**, read from the store's list of
    /// keys and never fetched: an add a start found unfinished is settled by it (Codex review
    /// of T-05-11b, P1).
    HasPassword,
    /// **Log in to both servers and leave** (0.5.0 T-05-CONNECTOR-ACCOUNTS): the incoming one,
    /// then the outgoing one, each on the road every other errand takes to its login.
    Connect,
}

impl MailErrand {
    /// The errand's name in the diagnostics line.
    fn errand_word(&self) -> &'static str {
        match self {
            Self::Mailboxes => "mailboxes",
            Self::Search { .. } => "search",
            Self::Read { .. } => "read",
            Self::Send { .. } => "send",
            Self::KeepPassword { .. } => "keep-password",
            Self::ForgetPassword => "forget-password",
            Self::HasPassword => "has-password",
            Self::Connect => "connect",
        }
    }
}

/// **What an errand found.**
#[derive(Debug)]
pub(crate) enum MailAnswer {
    /// The account's mailboxes.
    Mailboxes(Vec<imap::Mailbox>),
    /// The messages a search found, the newest first.
    Found(Vec<model::MailSummary>),
    /// The message read.
    Read(Box<model::MailMessage>),
    /// The message was accepted by the SMTP server.
    Sent {
        /// What became of the Sent copy.
        sent_copy: SentCopy,
    },
    /// The app password is kept.
    PasswordKept,
    /// No app password is kept under the account's key any more; `true` when one was there.
    PasswordForgotten(bool),
    /// Whether an app password is kept under the account's key.
    PasswordThere(bool),
    /// Both servers took the login.
    Connected,
}

/// **The Sent copy of a message the SMTP server accepted.** The send stands either way:
/// a mail already accepted is not recalled (MCN §5).
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum SentCopy {
    /// None was asked for: the provider files its own.
    NotAsked,
    /// Appended to the named mailbox.
    Filed,
    /// The append failed, for this reason.
    NotFiled(MailError),
}

/// **A server's own words** — the text of a refusal, a `BYE`, a 5xx reply — kept for the one
/// caller that means to show them, and printed by nothing else: this type has no `Display`,
/// and its `Debug` says only what it is. The words were also passed through
/// [`wire::Redactor`] before they were kept, which takes out the login and the app password
/// in every form a login sent them in: a second layer, not the first.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ServerWords(String);

impl ServerWords {
    /// Words already redacted (by [`wire::Redactor::server_words`]).
    fn redacted(words: String) -> Self {
        Self(words)
    }

    /// A server's words as a test plants them, to show they go nowhere.
    #[cfg(test)]
    pub(crate) fn planted(words: &str) -> Self {
        Self(words.to_owned())
    }

    /// **The words, redacted**, for a caller that shows them on purpose (the mail tools,
    /// plan ticket 27).
    pub(crate) fn redacted_text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ServerWords {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ServerWords(<withheld>)")
    }
}

/// **Why an errand failed.** Its `Display` and `Debug` are Folio's own words: what a server
/// said is a [`ServerWords`], which neither prints.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MailError {
    /// The connection or its TLS failed.
    Tls(TlsError),
    /// **The server offered no `STARTTLS`** on the road that needs it, so nothing was sent.
    NoTls {
        /// The server's host.
        host: String,
    },
    /// The server, under TLS, offers no login this client speaks.
    NoLoginOffered,
    /// **The server refused the app password.**
    PasswordRefused {
        /// The server's words.
        server_said: ServerWords,
    },
    /// A command was refused.
    Refused {
        /// Which step.
        step: &'static str,
        /// The server's words.
        server_said: ServerWords,
    },
    /// The SMTP server refused a recipient, so nothing was sent.
    RecipientRefused {
        /// The recipient.
        recipient: String,
        /// The server's words.
        server_said: ServerWords,
    },
    /// **The SMTP server did not accept the message.**
    DataRefused {
        /// The reply code (4xx: try later; 5xx: refused).
        code: u16,
        /// The server's words.
        server_said: ServerWords,
    },
    /// **The connection ended before the protocol's own end** of what was asked.
    Cut {
        /// Which step.
        step: &'static str,
    },
    /// A server line was longer than [`LINE_CEILING`].
    LineTooLong,
    /// A server announced a literal longer than [`LITERAL_CEILING`].
    LiteralTooLong {
        /// The length announced.
        length: u64,
    },
    /// One response carried more than [`RESPONSE_CEILING`].
    ResponseTooLong,
    /// A server's reply did not follow its protocol.
    Garbled {
        /// Which step.
        step: &'static str,
        /// What was wrong.
        what: &'static str,
    },
    /// **The frozen record does not match the send at the effect.**
    RecordMismatch {
        /// What differs.
        what: &'static str,
    },
    /// No message of that UID is in the mailbox.
    NoSuchMessage {
        /// The UID asked for.
        uid: u32,
    },
    /// **No app password is kept** under the account's key, so nothing was sent.
    NoPassword,
    /// What is kept under the account's key is not text, so it is no app password.
    PasswordNotText,
    /// **The secret store refused**: its error names the key and the step, never the value.
    SecretStore(SecretError),
    /// **The errand's worker panicked** (Codex review of T-05-11b, P1): the panic is contained
    /// at the worker's own boundary and answered as this, so an errand always answers; what the
    /// errand did before it is not known.
    Panicked,
}

impl fmt::Display for MailError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tls(error) => write!(f, "{error}"),
            Self::NoTls { host } => write!(
                f,
                "{host} offers no STARTTLS, so nothing was sent: a login is never sent unencrypted"
            ),
            Self::NoLoginOffered => {
                f.write_str("the server offers no way to log in with a password over TLS")
            }
            Self::PasswordRefused { .. } => {
                f.write_str("the server refused the password: an app password that no longer works")
            }
            Self::Refused { step, .. } => write!(f, "the server refused {step}"),
            Self::RecipientRefused { recipient, .. } => write!(
                f,
                "the server refused the recipient {recipient}, so the message was not sent"
            ),
            Self::DataRefused { code, .. } => {
                write!(f, "the server did not accept the message ({code})")
            }
            Self::Cut { step } => write!(f, "the connection ended during {step}"),
            Self::LineTooLong => {
                f.write_str("the server sent a line longer than a mail server sends")
            }
            Self::LiteralTooLong { length } => write!(
                f,
                "the server announced {length} bytes, more than one answer may carry"
            ),
            Self::ResponseTooLong => {
                f.write_str("the server's answer was longer than one answer may be")
            }
            Self::Garbled { step, what } => {
                write!(
                    f,
                    "the server's answer to {step} was not understood: {what}"
                )
            }
            Self::RecordMismatch { what } => write!(
                f,
                "the message was not sent: {what} is not what was shown when it was asked for"
            ),
            Self::NoSuchMessage { uid } => write!(f, "no message {uid} is in the mailbox"),
            Self::NoPassword => f.write_str("no app password is kept for this account"),
            Self::PasswordNotText => {
                f.write_str("what is kept for this account is not an app password")
            }
            Self::SecretStore(error) => write!(f, "the secret store refused: {error}"),
            Self::Panicked => f.write_str("the errand ended in a fault of Folio's own"),
        }
    }
}

impl std::error::Error for MailError {}

impl MailError {
    /// **The error's class, in a word of Folio's own**: what the diagnostics line says. No
    /// server's words, no host, no address, no system message is in it.
    pub(crate) fn outcome_word(&self) -> &'static str {
        match self {
            Self::Tls(error) => match error {
                TlsError::Unresolved { .. } => "tls-unresolved",
                TlsError::Unreachable { .. } => "tls-unreachable",
                TlsError::TimedOut(_) => "tls-timed-out",
                TlsError::CertificateRefused { .. } => "tls-certificate-refused",
                TlsError::Handshake { .. } => "tls-handshake-failed",
                TlsError::PlaintextBeforeHandshake => "tls-plaintext-before-handshake",
                TlsError::PlaintextTooLong => "tls-plaintext-too-long",
                TlsError::Closed(_) => "tls-closed",
                TlsError::RenegotiationRefused => "tls-renegotiation-refused",
                TlsError::Refused { .. } => "tls-upgrade-refused",
                TlsError::Transport { .. } => "tls-transport-failed",
                TlsError::Unsupported => "tls-unsupported",
            },
            Self::NoTls { .. } => "no-starttls",
            Self::NoLoginOffered => "no-login-offered",
            Self::PasswordRefused { .. } => "password-refused",
            Self::Refused { .. } => "refused",
            Self::RecipientRefused { .. } => "recipient-refused",
            Self::DataRefused { code, .. } if *code >= 500 => "message-refused",
            Self::DataRefused { .. } => "message-deferred",
            Self::Cut { .. } => "cut",
            Self::LineTooLong => "line-too-long",
            Self::LiteralTooLong { .. } => "literal-too-long",
            Self::ResponseTooLong => "response-too-long",
            Self::Garbled { .. } => "garbled",
            Self::RecordMismatch { .. } => "record-mismatch",
            Self::NoSuchMessage { .. } => "no-such-message",
            Self::NoPassword => "no-password",
            Self::PasswordNotText => "password-not-text",
            Self::SecretStore(_) => "secret-store-refused",
            Self::Panicked => "panicked",
        }
    }
}

/// **Why the door started no errand.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MailNotStarted {
    /// [`ERRANDS_CEILING`] errands are out.
    Busy,
    /// The system started no thread, with its words.
    NoThread(String),
}

/// **How the sockets are opened**: the trust and the deadlines. The product's is the
/// system's trust and the standard deadlines; a test's names its test root.
#[derive(Clone, Debug)]
pub(crate) struct MailRoad {
    /// Which roots a server's chain may end in.
    pub trust: TlsTrust,
    /// The deadlines.
    pub timeouts: TlsTimeouts,
}

/// **Where an errand's diagnostics line goes.**
pub(crate) type MailNote = Arc<dyn Fn(&str) + Send + Sync>;

/// **The door**: the road, the secret store the app passwords are kept in, the diagnostics
/// line's sink, and the count of errands out.
pub(crate) struct MailErrands {
    road: MailRoad,
    secrets: Arc<SecretStore>,
    note: MailNote,
    out: Arc<AtomicUsize>,
}

/// One errand's place in the count, given back when its worker ends (or never starts).
struct ErrandPlace(Arc<AtomicUsize>);

impl Drop for ErrandPlace {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl MailErrands {
    /// **The product's door**: the system's trust, the standard deadlines, the secret store
    /// of the account whose data folder is `data_folder` and whose home is `home`
    /// (`SecretStore::for_account`), and the diagnostics log.
    pub(crate) fn for_the_product(data_folder: &std::path::Path, home: &std::path::Path) -> Self {
        Self::on_road(
            MailRoad {
                trust: TlsTrust::System,
                timeouts: TlsTimeouts::STANDARD,
            },
            SecretStore::for_account(data_folder, home),
            Arc::new(|line: &str| crate::diagnostics::note(line)),
        )
    }

    /// A door on `road`, its app passwords in `secrets`, its lines to `note`.
    pub(crate) fn on_road(road: MailRoad, secrets: SecretStore, note: MailNote) -> Self {
        Self {
            road,
            secrets: Arc::new(secrets),
            note,
            out: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// **Run `errand` for `account` on a worker of its own**, and hand its outcome to
    /// `answer`, once, on that worker. Returns at once. The worker fetches the account's app
    /// password from the secret store under [`MailAccount::password_key`] (or, for
    /// [`MailErrand::KeepPassword`], keeps it there).
    ///
    /// # Errors
    ///
    /// [`MailNotStarted::Busy`] while [`ERRANDS_CEILING`] errands are out, or the system's
    /// refusal of a thread; `answer` is then never called.
    pub(crate) fn begin_mail_errand(
        &self,
        account: MailAccount,
        errand: MailErrand,
        answer: impl FnOnce(Result<MailAnswer, MailError>) + Send + 'static,
    ) -> Result<(), MailNotStarted> {
        if self
            .out
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count < ERRANDS_CEILING).then_some(count + 1)
            })
            .is_err()
        {
            return Err(MailNotStarted::Busy);
        }
        let place = ErrandPlace(Arc::clone(&self.out));
        let road = self.road.clone();
        let secrets = Arc::clone(&self.secrets);
        let note = Arc::clone(&self.note);
        bt_platform::spawn_at_priority(
            "folio-mail",
            bt_platform::ThreadPriority::BelowNormal,
            move |worker| {
                let held = place;
                let word = errand.errand_word();
                let host = match errand {
                    MailErrand::Send { .. } => account.smtp.host.clone(),
                    MailErrand::KeepPassword { .. }
                    | MailErrand::ForgetPassword
                    | MailErrand::HasPassword => "the secret store".to_owned(),
                    _ => account.imap.host.clone(),
                };
                // Contained (`contained_panic::contain`): a panic in the errand is its answer,
                // `Panicked`, not the process's end — the window hears every errand it began.
                let outcome = match crate::contained_panic::contain(|| {
                    run_mail_errand(worker, &road, &secrets, &account, errand)
                }) {
                    Ok(outcome) => outcome,
                    Err(_) => Err(MailError::Panicked),
                };
                note(&outcome_line(word, &host, &outcome));
                // The store and the place go before the answer: an answered errand holds
                // nothing of the door's.
                drop(secrets);
                drop(held);
                answer(outcome);
            },
        )
        .map(drop)
        .map_err(|error| MailNotStarted::NoThread(error.to_string()))
    }
}

/// **The errand, on its worker**: the password kept, or fetched and the errand run with it.
fn run_mail_errand(
    worker: &WorkerCtx,
    road: &MailRoad,
    secrets: &SecretStore,
    account: &MailAccount,
    errand: MailErrand,
) -> Result<MailAnswer, MailError> {
    // The password is fetched for an errand that logs in, and for nothing else.
    let session = || {
        MailCredentials::fetched_for(worker, secrets, account).map(|credentials| {
            let redactor = wire::Redactor::for_credentials(&credentials);
            (credentials, redactor)
        })
    };
    match errand {
        MailErrand::KeepPassword { password } => secrets
            .store_secret(worker, &account.password_key, &password.to_kept())
            .map(|()| MailAnswer::PasswordKept)
            .map_err(MailError::SecretStore),
        MailErrand::ForgetPassword => secrets
            .delete_secret(worker, &account.password_key)
            .map(MailAnswer::PasswordForgotten)
            .map_err(MailError::SecretStore),
        MailErrand::HasPassword => secrets
            .secret_keys(worker)
            .map(|keys| MailAnswer::PasswordThere(keys.contains(&account.password_key)))
            .map_err(MailError::SecretStore),
        MailErrand::Connect => {
            let (credentials, redactor) = session()?;
            imap::check_imap_login(worker, road, &credentials, &redactor)?;
            smtp::check_smtp_login(worker, road, &credentials, &redactor)?;
            Ok(MailAnswer::Connected)
        }
        MailErrand::Mailboxes => {
            let (credentials, redactor) = session()?;
            imap::list_mailboxes(worker, road, &credentials, &redactor).map(MailAnswer::Mailboxes)
        }
        MailErrand::Search {
            mailbox,
            query,
            limit,
        } => {
            let (credentials, redactor) = session()?;
            imap::search_mailbox(
                worker,
                road,
                &credentials,
                &redactor,
                &mailbox,
                &query,
                limit,
            )
            .map(MailAnswer::Found)
        }
        MailErrand::Read { mailbox, uid } => {
            let (credentials, redactor) = session()?;
            imap::read_message(worker, road, &credentials, &redactor, &mailbox, uid)
                .map(|message| MailAnswer::Read(Box::new(message)))
        }
        MailErrand::Send { record, sent_copy } => {
            let (credentials, redactor) = session()?;
            smtp::send_frozen(worker, road, &credentials, &redactor, &record)?;
            let sent_copy = match sent_copy {
                None => SentCopy::NotAsked,
                Some(mailbox) => match imap::file_sent_copy(
                    worker,
                    road,
                    &credentials,
                    &redactor,
                    &mailbox,
                    record.message_bytes(),
                ) {
                    Ok(()) => SentCopy::Filed,
                    Err(error) => SentCopy::NotFiled(error),
                },
            };
            Ok(MailAnswer::Sent { sent_copy })
        }
    }
}

/// **The diagnostics line of one errand**: what, where, and how it ended — never who, never
/// a secret, never a message's words.
fn outcome_line(word: &str, host: &str, outcome: &Result<MailAnswer, MailError>) -> String {
    let ended = match outcome {
        Ok(MailAnswer::Mailboxes(found)) => format!("{} mailboxes", found.len()),
        Ok(MailAnswer::Found(found)) => format!("{} found", found.len()),
        Ok(MailAnswer::Read(message)) => format!(
            "read{}",
            if message.truncated {
                ", cut at the ceiling"
            } else {
                ""
            }
        ),
        Ok(MailAnswer::Sent { sent_copy }) => match sent_copy {
            SentCopy::NotAsked => "accepted".to_owned(),
            SentCopy::Filed => "accepted, Sent copy filed".to_owned(),
            SentCopy::NotFiled(error) => {
                format!("accepted, Sent copy not filed: {}", error.outcome_word())
            }
        },
        Ok(MailAnswer::PasswordKept) => "kept".to_owned(),
        Ok(MailAnswer::PasswordForgotten(true)) => "deleted".to_owned(),
        Ok(MailAnswer::PasswordForgotten(false)) => "none was kept".to_owned(),
        Ok(MailAnswer::PasswordThere(true)) => "one is kept".to_owned(),
        Ok(MailAnswer::PasswordThere(false)) => "none is kept".to_owned(),
        Ok(MailAnswer::Connected) => "connected".to_owned(),
        Err(error) => format!("failed: {}", error.outcome_word()),
    };
    format!("mail: {word} at {host}: {ended}")
}
