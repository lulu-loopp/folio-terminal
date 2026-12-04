//! **A TLS client socket over the system's own TLS** (0.5.0 ticket T-05-TLS-SOCKET,
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §6.1).
//!
//! The mail road (IMAP and SMTP with an app password) needs a byte stream under TLS, and
//! until this module Folio had none: its one HTTP door ([`crate::http`]) is a request, not
//! a stream. The stream is the operating system's TLS, for the reasons that chose the
//! system's HTTP stack: **no package** (Schannel is a feature of the `windows` crate this
//! crate already carries, Network.framework is an `extern` block), and **the system's
//! certificate check** — its roots, its policy, its host-name match — rather than a
//! bundled trust store that would be a second, staler opinion about whom the person
//! trusts.
//!
//! # What a connection is
//!
//! - **Implicit TLS** ([`TlsStream::connect`]): the handshake is the first thing on the
//!   socket (IMAP on 993, SMTP on 465).
//! - **An upgrade** ([`TlsStream::connect_upgrading`]): a plaintext dialogue first — the
//!   caller's, through [`TlsPlaintext`] — and the handshake after it (SMTP's `STARTTLS`
//!   on 587, IMAP's). The dialogue ends in one of two ways and neither leaves a
//!   plaintext stream behind: it returns `Ok` and the handshake starts, or it returns an
//!   error and the connection is closed with that error. **There is no plaintext
//!   [`TlsStream`]**: a type that exists only after a handshake and a certificate check
//!   is how a failed upgrade cannot be carried on in the clear. Bytes the server sent
//!   after the dialogue and before the handshake (the injection of CVE-2011-0411) are
//!   refused as [`TlsError::PlaintextBeforeHandshake`], never read as the encrypted
//!   stream's first bytes.
//! - **The certificate check is the system's, and it is made before a byte of the
//!   caller's is sent under TLS**: Schannel's chain engine and its SSL policy with the
//!   host's name on Windows (`tls_schannel.rs`), `SecTrustEvaluateWithError` under
//!   `SecPolicyCreateSSL` with the host's name on macOS (`macos_tls.rs`). A refusal is
//!   [`TlsError::CertificateRefused`] with the system's own reason. There is no way to
//!   add a root, pin a certificate or skip the check: [`TlsTrust`] has one variant a
//!   shipped build can name.
//! - **Direct, never through a proxy.** The socket goes to the host's own address. It
//!   does not follow WinHTTP's proxy settings and does not claim to; on macOS the
//!   connection asks for no proxy. A machine that reaches mail only through a proxy is a
//!   known limit, and a failure to connect says the connection was direct
//!   ([`TlsError::Unreachable`]).
//! - **Bounded.** Every wait has a deadline ([`TlsTimeouts`], whose standard values are
//!   the named constants below), a read hands back at most the caller's buffer, and the
//!   plaintext phase holds at most [`PLAINTEXT_CEILING`] bytes unread — more is refused
//!   as it arrives ([`TlsError::PlaintextTooLong`]), not after it is kept. A deadline
//!   bounds a call as a whole, from its start: progress does not extend it, and the
//!   work a read does for the connection's own sake (a TLS 1.3 server's session
//!   ticket, a key update) is inside the read's deadline. A stream that timed out or
//!   failed is done: every later call answers the same error. Two waits are the
//!   system's and take no deadline, and both are named here as limits: on Windows the
//!   name's resolution (`getaddrinfo`, which cannot be cancelled) is answered when it
//!   returns, a resolution past the connect deadline as [`TlsError::TimedOut`]; on
//!   macOS the call returns at its deadline, but an evaluation of the chain already
//!   under way (`SecTrustEvaluateWithError`, synchronous on its own queue) runs to its
//!   end there, and its verdict goes nowhere.
//! - **On a worker.** Every call that can wait — the resolution, the connection, the
//!   handshake, a read, a write, the close — takes the [`WorkerCtx`] a worker body is
//!   lent (`crate::spawn_at_priority`), and a stream borrows it for its life, so no
//!   window thread can open one or wait on one (`window_waits.tsv`, `# effects`: the
//!   macOS arm's one wait is a `worker-door-body`). The stream is not `Send`: it lives
//!   and ends inside the worker body that opened it.
//! - **Closed in order.** [`TlsStream::close`] sends `close_notify` before the socket
//!   goes. On Windows [`TlsStream::read`] answers `Ok(0)` only after the peer's
//!   `close_notify`, and a peer that drops the connection without one is
//!   [`TlsError::Closed`], because a truncated stream is not an ended one. **On macOS
//!   the two ends read alike**: Network.framework reports a socket ended after the
//!   handshake as the end of the stream whether or not `close_notify` came first
//!   (measured, `macos_tls.rs`), so `Ok(0)` there means "the stream ended". A caller
//!   whose protocol has its own end — IMAP's tagged `LOGOUT`, SMTP's `221` — reads
//!   that end, and treats an `Ok(0)` before it as a connection that was cut.
//!
//! # Where the platforms are
//!
//! `arm` is Schannel on Windows, Network.framework on macOS, and a refusal by name
//! ([`TlsError::Unsupported`]) elsewhere; this file is the one contract the three keep.

use std::fmt;
use std::io;
use std::time::Duration;

use crate::admission::WorkerCtx;

/// **How long connecting may take** in all: the name's resolution, then every address
/// it resolves to in turn, each with what is left.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// **How long the handshake and the certificate check may take together**, from the
/// first byte of the client's hello to the verdict on the server's chain (revocation
/// fetches included).
pub const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);

/// **How long one read, one write or the close may take** after the handshake, and one
/// read or write in the plaintext dialogue before it — the call as a whole: a peer that
/// sends a little at a time, or records with nothing in them, does not extend it.
pub const IO_TIMEOUT: Duration = Duration::from_secs(60);

/// **The most the plaintext phase holds unread** before the caller reads it. A server
/// line longer than this before `STARTTLS` is not one any mail protocol sends.
pub const PLAINTEXT_CEILING: usize = 16 * 1024;

/// **Whom a connection goes to**: the host's name — what the certificate is checked
/// against and what the handshake names (SNI) — and the port.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TlsPeer<'a> {
    /// The host's name, or an address literal: `imap.gmail.com`.
    pub host: &'a str,
    /// The port: 993, 465, 587.
    pub port: u16,
}

/// **Which roots a server's chain may end in.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TlsTrust {
    /// The system's own trusted roots, policy and host-name check — the product's
    /// only trust.
    System,
    /// **Tests only**: a chain whose only trusted root is this certificate (DER) —
    /// the loopback server's test root, which is installed nowhere. The check is
    /// otherwise the system's: the same policy, the same host-name match.
    #[cfg(any(test, feature = "trust-harness"))]
    #[doc(hidden)]
    TestRoot(Vec<u8>),
}

/// **The deadlines of one connection.** [`TlsTimeouts::STANDARD`] is what the product
/// uses; a test names shorter ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TlsTimeouts {
    /// Connecting, resolution included ([`CONNECT_TIMEOUT`]).
    pub connect: Duration,
    /// The handshake and the certificate check ([`HANDSHAKE_TIMEOUT`]).
    pub handshake: Duration,
    /// One read, one write or the close, whole ([`IO_TIMEOUT`]).
    pub io: Duration,
}

impl TlsTimeouts {
    /// The named constants.
    pub const STANDARD: Self = Self {
        connect: CONNECT_TIMEOUT,
        handshake: HANDSHAKE_TIMEOUT,
        io: IO_TIMEOUT,
    };
}

/// **Where in a connection's life something happened.**
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TlsPhase {
    /// Opening the socket.
    Connect,
    /// The plaintext dialogue before an upgrade.
    Plaintext,
    /// The handshake and the certificate check.
    Handshake,
    /// Reading after the handshake.
    Read,
    /// Writing after the handshake.
    Write,
}

impl fmt::Display for TlsPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Connect => "while connecting",
            Self::Plaintext => "before the handshake",
            Self::Handshake => "during the handshake",
            Self::Read => "while reading",
            Self::Write => "while writing",
        })
    }
}

/// **Why a connection failed**, in words a person can be shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TlsError {
    /// The host's name resolved to no address.
    Unresolved {
        /// The name asked for.
        host: String,
        /// The resolver's words.
        reason: String,
    },
    /// No address of the host accepted a direct connection.
    Unreachable {
        /// The name asked for.
        host: String,
        /// The port.
        port: u16,
        /// The last address's failure.
        reason: String,
    },
    /// A deadline of [`TlsTimeouts`] passed.
    TimedOut(TlsPhase),
    /// **The system refused the server's certificate**, for this reason.
    CertificateRefused {
        /// The system's own words for the refusal.
        reason: String,
    },
    /// The handshake failed for a reason other than the certificate.
    Handshake {
        /// The system's words.
        reason: String,
    },
    /// **The server sent bytes after the plaintext dialogue and before the
    /// handshake** — bytes that would otherwise pass for the encrypted stream's.
    PlaintextBeforeHandshake,
    /// The plaintext dialogue held more than [`PLAINTEXT_CEILING`] bytes unread.
    PlaintextTooLong,
    /// **The peer closed the connection** — before the handshake finished, or after
    /// it without `close_notify`.
    Closed(TlsPhase),
    /// The server asked to renegotiate a TLS 1.2 session, which this socket refuses.
    RenegotiationRefused,
    /// **The caller's plaintext dialogue refused the upgrade** (a server that
    /// answered `STARTTLS` with no): the caller's words.
    Refused {
        /// Why the dialogue stopped.
        reason: String,
    },
    /// The socket failed under the connection.
    Transport {
        /// When.
        phase: TlsPhase,
        /// The system's words.
        reason: String,
    },
    /// This platform has no TLS this socket can use.
    Unsupported,
}

impl fmt::Display for TlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unresolved { host, reason } => write!(f, "{host} did not resolve: {reason}"),
            Self::Unreachable { host, port, reason } => write!(
                f,
                "{host}:{port} could not be reached directly, without a proxy: {reason}"
            ),
            Self::TimedOut(phase) => write!(f, "the server did not answer in time {phase}"),
            Self::CertificateRefused { reason } => {
                write!(f, "the server's certificate was refused: {reason}")
            }
            Self::Handshake { reason } => write!(f, "the TLS handshake failed: {reason}"),
            Self::PlaintextBeforeHandshake => {
                f.write_str("the server sent unencrypted data before the TLS handshake")
            }
            Self::PlaintextTooLong => f.write_str(
                "the server sent more unencrypted data before the TLS handshake than was asked for",
            ),
            Self::Closed(phase) => write!(f, "the server closed the connection {phase}"),
            Self::RenegotiationRefused => {
                f.write_str("the server asked to renegotiate the TLS session")
            }
            Self::Refused { reason } => write!(f, "the server refused TLS: {reason}"),
            Self::Transport { phase, reason } => {
                write!(f, "the connection failed {phase}: {reason}")
            }
            Self::Unsupported => f.write_str("this system has no TLS connection for Folio"),
        }
    }
}

impl std::error::Error for TlsError {}

impl TlsError {
    /// **The error as `std::io` reads it**: a timeout keeps `TimedOut`, a closed
    /// connection is `UnexpectedEof`, no TLS is `Unsupported`, the rest `Other`, and
    /// the `TlsError` rides inside with its words.
    ///
    /// A method rather than `From<TlsError> for io::Error`: an impl of a foreign trait
    /// on `io::Error` belongs, to the native-labels guard, to every body that names an
    /// `Error` — every menu and dialog's among them — and would carry this error's
    /// words into their reach (`docs/ARCHITECTURE-GUARDS.md`, "Native labels").
    #[must_use]
    pub fn into_io_error(self) -> io::Error {
        let kind = match self {
            TlsError::TimedOut(_) => io::ErrorKind::TimedOut,
            TlsError::Closed(_) => io::ErrorKind::UnexpectedEof,
            TlsError::Unsupported => io::ErrorKind::Unsupported,
            _ => io::ErrorKind::Other,
        };
        io::Error::new(kind, self)
    }
}

/// **The plaintext dialogue before an upgrade**: the socket, in the clear, until the
/// dialogue returns. Read it as a [`io::BufRead`] (a line at a time is what the mail
/// protocols speak), write it as a [`io::Write`].
///
/// Whatever is read into its buffer and not consumed when the dialogue returns is a
/// server that spoke out of turn: [`TlsError::PlaintextBeforeHandshake`].
pub struct TlsPlaintext<'w> {
    worker: &'w WorkerCtx,
    plain: arm::Plain,
    /// Read from the socket and not yet consumed: `buffer[start..]`.
    buffer: Vec<u8>,
    start: usize,
    /// The first failure, answered again by every later call.
    broken: Option<TlsError>,
}

#[cfg(test)]
impl TlsPlaintext<'_> {
    /// **Tests only: whether the server's next bytes have reached the arm** — the
    /// socket on Windows, the framer's queue on macOS — waited for up to the I/O
    /// deadline and left where they are, so a test can make the arm's own check of
    /// pending input the one that meets them.
    pub(crate) fn input_has_arrived(&mut self) -> bool {
        self.plain.input_has_arrived(self.worker)
    }
}

impl TlsPlaintext<'_> {
    fn fail(&mut self, error: TlsError) -> TlsError {
        self.broken.get_or_insert(error).clone()
    }
}

impl io::Read for TlsPlaintext<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let available = io::BufRead::fill_buf(self)?;
        let count = available.len().min(out.len());
        out[..count].copy_from_slice(&available[..count]);
        io::BufRead::consume(self, count);
        Ok(count)
    }
}

impl io::BufRead for TlsPlaintext<'_> {
    fn fill_buf(&mut self) -> io::Result<&[u8]> {
        if let Some(error) = &self.broken {
            return Err(error.clone().into_io_error());
        }
        if self.start == self.buffer.len() {
            self.buffer.clear();
            self.start = 0;
            let mut chunk = vec![0u8; PLAINTEXT_CEILING];
            match self.plain.read_in_the_clear(self.worker, &mut chunk) {
                Ok(count) => self.buffer.extend_from_slice(&chunk[..count]),
                Err(error) => return Err(self.fail(error).into_io_error()),
            }
        }
        Ok(&self.buffer[self.start..])
    }

    fn consume(&mut self, amount: usize) {
        self.start = (self.start + amount).min(self.buffer.len());
    }
}

impl io::Write for TlsPlaintext<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if let Some(error) = &self.broken {
            return Err(error.clone().into_io_error());
        }
        match self.plain.write_all(self.worker, data) {
            Ok(()) => Ok(data.len()),
            Err(error) => Err(self.fail(error).into_io_error()),
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// **A TLS stream** whose handshake finished and whose server's certificate the
/// system accepted for the host it was asked for.
pub struct TlsStream<'w> {
    worker: &'w WorkerCtx,
    session: arm::Session,
    /// The first failure, answered again by every later call.
    broken: Option<TlsError>,
    /// Whether the peer's `close_notify` has been read.
    ended: bool,
}

impl fmt::Debug for TlsStream<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TlsStream")
            .field("broken", &self.broken)
            .field("ended", &self.ended)
            .finish_non_exhaustive()
    }
}

impl<'w> TlsStream<'w> {
    /// **Implicit TLS**: connect to `peer` directly and hand shake at once.
    ///
    /// # Errors
    ///
    /// Every [`TlsError`] but [`TlsError::Refused`] and the plaintext ones.
    pub fn connect(
        worker: &'w WorkerCtx,
        peer: TlsPeer<'_>,
        trust: &TlsTrust,
        timeouts: TlsTimeouts,
    ) -> Result<Self, TlsError> {
        let plain = arm::Plain::open(worker, peer, trust, timeouts, arm::Start::Handshake)?;
        Ok(Self::secured(worker, plain.secure(worker)?))
    }

    /// **An upgrade**: connect to `peer` directly, let `dialogue` speak in the clear,
    /// and hand shake when it returns `Ok`.
    ///
    /// # Errors
    ///
    /// The dialogue's own error, unchanged (the connection is closed with it), or a
    /// [`TlsError`] of the connection.
    pub fn connect_upgrading(
        worker: &'w WorkerCtx,
        peer: TlsPeer<'_>,
        trust: &TlsTrust,
        timeouts: TlsTimeouts,
        dialogue: impl FnOnce(&mut TlsPlaintext<'w>) -> Result<(), TlsError>,
    ) -> Result<Self, TlsError> {
        let plain = arm::Plain::open(worker, peer, trust, timeouts, arm::Start::Plaintext)?;
        let mut plaintext = TlsPlaintext {
            worker,
            plain,
            buffer: Vec::new(),
            start: 0,
            broken: None,
        };
        dialogue(&mut plaintext)?;
        if let Some(error) = plaintext.broken {
            return Err(error);
        }
        if plaintext.start != plaintext.buffer.len() {
            return Err(TlsError::PlaintextBeforeHandshake);
        }
        Ok(Self::secured(worker, plaintext.plain.secure(worker)?))
    }

    const fn secured(worker: &'w WorkerCtx, session: arm::Session) -> Self {
        Self {
            worker,
            session,
            broken: None,
            ended: false,
        }
    }

    fn fail(&mut self, error: TlsError) -> TlsError {
        self.broken.get_or_insert(error).clone()
    }

    /// **Read what the peer sent**, at most `out.len()` bytes; `Ok(0)` once the peer
    /// has ended the stream (and for an empty `out`) — with `close_notify` on Windows,
    /// and with or without it on macOS (the module's note).
    ///
    /// # Errors
    ///
    /// [`TlsError::TimedOut`] after [`TlsTimeouts::io`] of silence,
    /// [`TlsError::Closed`] for a connection dropped without `close_notify`, or a
    /// failure of the record layer.
    pub fn read(&mut self, out: &mut [u8]) -> Result<usize, TlsError> {
        if let Some(error) = &self.broken {
            return Err(error.clone());
        }
        if self.ended || out.is_empty() {
            return Ok(0);
        }
        match self.session.read_decrypted(self.worker, out) {
            Ok(0) => {
                self.ended = true;
                Ok(0)
            }
            Ok(count) => Ok(count),
            Err(error) => Err(self.fail(error)),
        }
    }

    /// **Send all of `data`**, encrypted.
    ///
    /// # Errors
    ///
    /// [`TlsError::TimedOut`] when the peer takes none of it for
    /// [`TlsTimeouts::io`], or a failure of the socket.
    pub fn write_all(&mut self, data: &[u8]) -> Result<(), TlsError> {
        if let Some(error) = &self.broken {
            return Err(error.clone());
        }
        self.session
            .write_all(self.worker, data)
            .map_err(|error| self.fail(error))
    }

    /// **End the stream**: send `close_notify`, then close the socket.
    ///
    /// # Errors
    ///
    /// The stream's earlier failure, or the failure to send the alert.
    pub fn close(self) -> Result<(), TlsError> {
        if let Some(error) = self.broken {
            return Err(error);
        }
        self.session.close(self.worker)
    }
}

impl io::Read for TlsStream<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        Self::read(self, out).map_err(TlsError::into_io_error)
    }
}

impl io::Write for TlsStream<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.write_all(data).map_err(TlsError::into_io_error)?;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// **The deadline of a phase that may span several waits**: what is left of it, or
/// the phase's timeout when it has passed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TlsDeadline {
    at: std::time::Instant,
    phase: TlsPhase,
}

impl TlsDeadline {
    pub(crate) fn ending_after(length: Duration, phase: TlsPhase) -> Self {
        Self {
            at: std::time::Instant::now() + length,
            phase,
        }
    }

    /// What is left, never zero.
    pub(crate) fn remaining(self) -> Result<Duration, TlsError> {
        let left = self.at.saturating_duration_since(std::time::Instant::now());
        if left.is_zero() {
            Err(TlsError::TimedOut(self.phase))
        } else {
            Ok(left)
        }
    }
}

#[cfg(windows)]
#[path = "tls_schannel.rs"]
pub(crate) mod arm;

#[cfg(target_os = "macos")]
#[path = "macos_tls.rs"]
pub(crate) mod arm;

/// **No TLS** on a platform with neither system stack: every connection is refused by
/// name before a socket is opened.
#[cfg(all(not(windows), not(target_os = "macos")))]
pub(crate) mod arm {
    use super::{TlsError, TlsPeer, TlsTimeouts, TlsTrust};
    use crate::admission::WorkerCtx;

    /// How a connection starts.
    pub(crate) enum Start {
        Handshake,
        Plaintext,
    }

    /// A connection before its handshake — none here.
    pub(crate) enum Plain {}

    /// A connection after its handshake — none here.
    pub(crate) enum Session {}

    impl Plain {
        pub(crate) fn open(
            _worker: &WorkerCtx,
            _peer: TlsPeer<'_>,
            _trust: &TlsTrust,
            _timeouts: TlsTimeouts,
            _start: Start,
        ) -> Result<Self, TlsError> {
            Err(TlsError::Unsupported)
        }

        pub(crate) fn read_in_the_clear(
            &mut self,
            _worker: &WorkerCtx,
            _out: &mut [u8],
        ) -> Result<usize, TlsError> {
            match *self {}
        }

        #[cfg(test)]
        pub(crate) fn input_has_arrived(&mut self, _worker: &WorkerCtx) -> bool {
            match *self {}
        }

        pub(crate) fn write_all(
            &mut self,
            _worker: &WorkerCtx,
            _data: &[u8],
        ) -> Result<(), TlsError> {
            match *self {}
        }

        pub(crate) fn secure(self, _worker: &WorkerCtx) -> Result<Session, TlsError> {
            match self {}
        }
    }

    impl Session {
        pub(crate) fn read_decrypted(
            &mut self,
            _worker: &WorkerCtx,
            _out: &mut [u8],
        ) -> Result<usize, TlsError> {
            match *self {}
        }

        pub(crate) fn write_all(
            &mut self,
            _worker: &WorkerCtx,
            _data: &[u8],
        ) -> Result<(), TlsError> {
            match *self {}
        }

        pub(crate) fn close(self, _worker: &WorkerCtx) -> Result<(), TlsError> {
            match self {}
        }
    }
}

#[cfg(test)]
#[path = "tls_tests.rs"]
mod tests;
