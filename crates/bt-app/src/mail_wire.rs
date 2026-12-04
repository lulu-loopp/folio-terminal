//! **The bytes under both mail protocols**: a server's lines and IMAP's literals, read with a
//! ceiling, from the plaintext dialogue before an upgrade or from the TLS stream after it;
//! and the redactor every server word passes before it reaches an error or a log line.
//!
//! The plaintext dialogue is read **through [`TlsPlaintext`]'s own buffer, a line at a time
//! and never past one**: what the server sends after the answer to `STARTTLS` stays in that
//! buffer, where the socket refuses it as [`TlsError::PlaintextBeforeHandshake`] (the
//! injection of CVE-2011-0411). A buffer of this module's own in front of it would swallow
//! those bytes and hide them.

use std::io::{BufRead, Write};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bt_platform::tls::{TlsError, TlsPhase, TlsPlaintext, TlsStream};

use super::{MailCredentials, MailError, ServerWords};

/// **The secrets of one errand, taken out of every server word** an error keeps: the app
/// password and the login as they are, and in every form a login sends them in — base64
/// (SASL `PLAIN`'s `\0login\0password`, and each alone) and IMAP's quoted string (`"` and
/// `\` each escaped with `\`) — so a server that echoes what it heard echoes none of them.
/// The second layer: the first is [`ServerWords`], which nothing prints.
pub(crate) struct Redactor {
    needles: Vec<String>,
}

/// What a secret is replaced with.
const REDACTED: &str = "<redacted>";

/// **The most of a server's words an error carries**, in characters.
const SERVER_WORDS_CEILING: usize = 300;

impl Redactor {
    /// The redactor of `credentials`.
    pub(crate) fn for_credentials(credentials: &MailCredentials) -> Self {
        let login = credentials.login.as_str();
        let password = credentials.password.reveal_for_login();
        let mut plain = Vec::with_capacity(login.len() + password.len() + 2);
        plain.push(0);
        plain.extend_from_slice(login.as_bytes());
        plain.push(0);
        plain.extend_from_slice(password.as_bytes());
        let mut needles: Vec<String> = [
            password.to_owned(),
            quoted_form(password),
            BASE64.encode(&plain),
            BASE64.encode(password),
            BASE64.encode(login),
            login.to_owned(),
            quoted_form(login),
        ]
        .into_iter()
        .filter(|needle| !needle.is_empty())
        .collect();
        // The longest first, so a secret inside a longer one is not cut in half first.
        needles.sort_by_key(|needle| std::cmp::Reverse(needle.len()));
        needles.dedup();
        Self { needles }
    }

    /// **A server's words, fit for an error**: read as UTF-8 (lossily), every secret
    /// replaced, control characters dropped, and cut at [`SERVER_WORDS_CEILING`].
    pub(crate) fn server_words(&self, raw: &[u8]) -> ServerWords {
        let mut text: String = String::from_utf8_lossy(raw)
            .chars()
            .filter(|character| !character.is_control())
            .collect();
        for needle in &self.needles {
            if text.contains(needle.as_str()) {
                text = text.replace(needle.as_str(), REDACTED);
            }
        }
        let mut words: String = text.trim().chars().take(SERVER_WORDS_CEILING).collect();
        if text.trim().chars().count() > SERVER_WORDS_CEILING {
            words.push('…');
        }
        ServerWords::redacted(words)
    }
}

/// **`value` as an IMAP quoted string carries it**, the quotes left off: `"` and `\` each
/// after a `\` (how `mail_imap.rs`'s `quoted` writes `LOGIN`'s arguments).
fn quoted_form(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        if matches!(character, '"' | '\\') {
            out.push('\\');
        }
        out.push(character);
    }
    out
}

/// **The TLS stream after its handshake**, with this module's read buffer in front of it.
pub(crate) struct SecuredWire<'w> {
    stream: TlsStream<'w>,
    buffer: Vec<u8>,
    start: usize,
}

/// How much one read from the TLS stream asks for.
const READ_CHUNK: usize = 16 * 1024;

impl<'w> SecuredWire<'w> {
    /// A stream whose reads this wire buffers.
    pub(crate) fn over_stream(stream: TlsStream<'w>) -> Self {
        Self {
            stream,
            buffer: Vec::new(),
            start: 0,
        }
    }

    /// **End the stream**: `close_notify`, then the socket. Its failure is the session's
    /// own end's to ignore: what the session was for is done.
    pub(crate) fn close_secured(self) {
        let _ = self.stream.close();
    }
}

/// **One side of a connection**, before the handshake or after it.
pub(crate) enum Wire<'a, 'w> {
    /// The plaintext dialogue, read through the socket's own buffer.
    Clear(&'a mut TlsPlaintext<'w>),
    /// The TLS stream.
    Secured(&'a mut SecuredWire<'w>),
}

/// A plaintext dialogue's `std::io` failure, as the TLS error it carries.
fn clear_failure(error: std::io::Error) -> MailError {
    let words = error.to_string();
    match error
        .into_inner()
        .and_then(|inner| inner.downcast::<TlsError>().ok())
    {
        Some(tls) => MailError::Tls(*tls),
        None => MailError::Tls(TlsError::Transport {
            phase: TlsPhase::Plaintext,
            reason: words,
        }),
    }
}

impl Wire<'_, '_> {
    /// **What is buffered, reading more when nothing is**: empty at the end of the stream.
    fn wire_available(&mut self) -> Result<&[u8], MailError> {
        match self {
            Wire::Clear(plain) => plain.fill_buf().map_err(clear_failure),
            Wire::Secured(secured) => {
                if secured.start == secured.buffer.len() {
                    secured.buffer.clear();
                    secured.start = 0;
                    secured.buffer.resize(READ_CHUNK, 0);
                    let count = match secured.stream.read(&mut secured.buffer) {
                        Ok(count) => count,
                        Err(error) => {
                            secured.buffer.clear();
                            return Err(MailError::Tls(error));
                        }
                    };
                    secured.buffer.truncate(count);
                }
                Ok(&secured.buffer[secured.start..])
            }
        }
    }

    /// Mark `amount` bytes of [`Self::wire_available`]'s as read.
    fn wire_consume(&mut self, amount: usize) {
        match self {
            Wire::Clear(plain) => plain.consume(amount),
            Wire::Secured(secured) => {
                secured.start = (secured.start + amount).min(secured.buffer.len());
            }
        }
    }

    /// **One line, its `\r\n` (or bare `\n`) taken off**, at most `ceiling` bytes long.
    /// Nothing after the line's end is read from the buffer.
    ///
    /// # Errors
    ///
    /// [`MailError::Cut`] at the end of the stream before the line's end,
    /// [`MailError::LineTooLong`] past `ceiling`, or the connection's failure.
    pub(crate) fn wire_line(
        &mut self,
        step: &'static str,
        ceiling: usize,
    ) -> Result<Vec<u8>, MailError> {
        let mut line = Vec::new();
        loop {
            let available = self.wire_available()?;
            if available.is_empty() {
                return Err(MailError::Cut { step });
            }
            if let Some(end) = available.iter().position(|byte| *byte == b'\n') {
                if line.len() + end > ceiling {
                    return Err(MailError::LineTooLong);
                }
                line.extend_from_slice(&available[..end]);
                self.wire_consume(end + 1);
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                return Ok(line);
            }
            let count = available.len();
            if line.len() + count > ceiling {
                return Err(MailError::LineTooLong);
            }
            line.extend_from_slice(available);
            self.wire_consume(count);
        }
    }

    /// **Exactly `length` bytes**: an IMAP literal whose length its one caller
    /// (`mail_imap.rs`'s `read_response`) checked against [`super::LITERAL_CEILING`], read in
    /// pieces as they come, never sized up front by what the server announced.
    ///
    /// # Errors
    ///
    /// [`MailError::Cut`] at the end of the stream before `length` bytes, or the
    /// connection's failure.
    pub(crate) fn wire_exactly(
        &mut self,
        step: &'static str,
        length: u64,
    ) -> Result<Vec<u8>, MailError> {
        let wanted = usize::try_from(length).map_err(|_| MailError::LiteralTooLong { length })?;
        let mut out = Vec::new();
        while out.len() < wanted {
            let available = self.wire_available()?;
            if available.is_empty() {
                return Err(MailError::Cut { step });
            }
            let count = available.len().min(wanted - out.len());
            out.extend_from_slice(&available[..count]);
            self.wire_consume(count);
        }
        Ok(out)
    }

    /// **Send `data`.**
    ///
    /// # Errors
    ///
    /// The connection's failure.
    pub(crate) fn wire_send(&mut self, data: &[u8]) -> Result<(), MailError> {
        match self {
            Wire::Clear(plain) => plain.write_all(data).map_err(clear_failure),
            Wire::Secured(secured) => secured.stream.write_all(data).map_err(MailError::Tls),
        }
    }
}
