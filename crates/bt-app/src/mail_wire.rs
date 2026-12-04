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

/// **Bytes that hold a secret, overwritten where they live when they go** (Codex second pass of
/// T-05-11b, P1): the app password, the forms a login sends it in, and a command line that
/// carries one. Every byte of the allocation is overwritten when it drops
/// ([`crate::text_field::wipe_bytes`]), on an error's way out as on success's; and an append
/// that would not fit moves the bytes into a larger allocation of its own and overwrites the old
/// one, so growing leaves no ordinary copy behind either. A courtesy to the memory, not a
/// boundary, as [`super::MailSecret`]'s is: copies the TLS stack makes are out of its reach.
pub(crate) struct SecretBytes(Vec<u8>);

impl SecretBytes {
    /// Room for `capacity` bytes, none written.
    pub(crate) fn with_room(capacity: usize) -> Self {
        Self(Vec::with_capacity(capacity))
    }

    /// **`bytes` appended**, into a larger allocation if this one has no room (the old one
    /// overwritten as it goes).
    pub(crate) fn append_secret(&mut self, bytes: &[u8]) {
        let needed = self.0.len() + bytes.len();
        if needed > self.0.capacity() {
            let mut larger = Self::with_room(needed.max(self.0.capacity() * 2));
            larger.0.extend_from_slice(&self.0);
            // `larger` holds the old allocation after the swap, and overwrites it as it drops.
            std::mem::swap(self, &mut larger);
        }
        self.0.extend_from_slice(bytes);
    }

    /// **`input` in base64 appended**, encoded straight into this allocation: no buffer of the
    /// encoder's own holds it on the way.
    pub(crate) fn append_base64(&mut self, input: &[u8]) {
        let encoded = base64::encoded_len(input.len(), true)
            .expect("a secret's base64 length fits in memory");
        let at = self.0.len();
        if at + encoded > self.0.capacity() {
            let mut larger = Self::with_room((at + encoded).max(self.0.capacity() * 2));
            larger.0.extend_from_slice(&self.0);
            // As in `append`: the old allocation is overwritten as `larger` drops.
            std::mem::swap(self, &mut larger);
        }
        self.0.extend(std::iter::repeat_n(0, encoded));
        let written = BASE64
            .encode_slice(input, &mut self.0[at..])
            .expect("the room is the encoded length");
        self.0.truncate(at + written);
    }

    /// The bytes.
    pub(crate) fn secret_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The bytes as text: every one of them is, for what this module builds (a login, a
    /// password, base64, IMAP's quoted form).
    pub(crate) fn secret_text(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or_default()
    }

    /// How many bytes the allocation holds, for the tests that check a line is built at its
    /// size.
    #[cfg(test)]
    pub(crate) fn room(&self) -> usize {
        self.0.capacity()
    }

    /// Overwritten and empty, the allocation kept.
    pub(crate) fn wipe_secret(&mut self) {
        crate::text_field::wipe_bytes(&mut self.0);
    }
}

impl Drop for SecretBytes {
    fn drop(&mut self) {
        crate::text_field::wipe_bytes(&mut self.0);
    }
}

/// **SASL `PLAIN`'s message**: `\0login\0password`, in a wiping owner of its exact size.
pub(crate) fn sasl_plain(login: &[u8], password: &[u8]) -> SecretBytes {
    let mut plain = SecretBytes::with_room(login.len() + password.len() + 2);
    plain.append_secret(&[0]);
    plain.append_secret(login);
    plain.append_secret(&[0]);
    plain.append_secret(password);
    plain
}

/// **`input` in base64**, in a wiping owner of its exact size.
pub(crate) fn base64_secret(input: &[u8]) -> SecretBytes {
    let mut encoded = SecretBytes::with_room(
        base64::encoded_len(input.len(), true).expect("a secret's base64 length fits in memory"),
    );
    encoded.append_base64(input);
    encoded
}

/// **A command line that carries a secret**: `head`, `input` in base64, then CRLF, in a wiping
/// owner of its exact size.
pub(crate) fn base64_line(head: &[u8], input: &[u8]) -> SecretBytes {
    let encoded =
        base64::encoded_len(input.len(), true).expect("a secret's base64 length fits in memory");
    let mut line = SecretBytes::with_room(head.len() + encoded + 2);
    line.append_secret(head);
    line.append_base64(input);
    line.append_secret(b"\r\n");
    line
}

/// **The secrets of one errand, taken out of every server word** an error keeps: the app
/// password and the login as they are, and in every form a login sends them in — base64
/// (SASL `PLAIN`'s `\0login\0password`, and each alone) and IMAP's quoted string (`"` and
/// `\` each escaped with `\`) — so a server that echoes what it heard echoes none of them.
/// The second layer: the first is [`ServerWords`], which nothing prints.
///
/// Every needle is a [`SecretBytes`], each built at its exact size, so the redactor's copies of
/// the password are overwritten when it goes — those it dedups away included — on every way an
/// errand ends (Codex second pass of T-05-11b, P1).
pub(crate) struct Redactor {
    needles: Vec<SecretBytes>,
}

/// What a secret is replaced with.
const REDACTED: &str = "<redacted>";

/// **The most of a server's words an error carries**, in characters.
const SERVER_WORDS_CEILING: usize = 300;

impl Redactor {
    /// The redactor of `credentials`.
    pub(crate) fn for_credentials(credentials: &MailCredentials) -> Self {
        let login = credentials.login.as_bytes();
        let password = credentials.password.reveal_for_login().as_bytes();
        let plain = sasl_plain(login, password);
        let as_it_is = |value: &[u8]| {
            let mut copy = SecretBytes::with_room(value.len());
            copy.append_secret(value);
            copy
        };
        let mut needles: Vec<SecretBytes> = [
            as_it_is(password),
            quoted_form(password),
            base64_secret(plain.secret_bytes()),
            base64_secret(password),
            base64_secret(login),
            as_it_is(login),
            quoted_form(login),
        ]
        .into_iter()
        .filter(|needle| !needle.secret_bytes().is_empty())
        .collect();
        // The longest first, so a secret inside a longer one is not cut in half first.
        needles.sort_by_key(|needle| std::cmp::Reverse(needle.secret_bytes().len()));
        needles.dedup_by(|one, other| one.secret_bytes() == other.secret_bytes());
        Self { needles }
    }

    /// **A server's words, fit for an error**: read as UTF-8 (lossily), every secret
    /// replaced, control characters dropped, and cut at [`SERVER_WORDS_CEILING`]. The text on
    /// its way, which may carry an echoed secret, is overwritten as each step leaves it.
    pub(crate) fn server_words(&self, raw: &[u8]) -> ServerWords {
        let lossy = String::from_utf8_lossy(raw);
        let mut text = String::with_capacity(lossy.len());
        text.extend(lossy.chars().filter(|character| !character.is_control()));
        if let std::borrow::Cow::Owned(mut read) = lossy {
            crate::text_field::wipe_string(&mut read);
        }
        for needle in &self.needles {
            let needle = needle.secret_text();
            if !needle.is_empty() && text.contains(needle) {
                let mut redacted = redact(&text, needle);
                std::mem::swap(&mut text, &mut redacted);
                crate::text_field::wipe_string(&mut redacted);
            }
        }
        let mut words: String = text.trim().chars().take(SERVER_WORDS_CEILING).collect();
        if text.trim().chars().count() > SERVER_WORDS_CEILING {
            words.push('…');
        }
        crate::text_field::wipe_string(&mut text);
        ServerWords::redacted(words)
    }

    /// The needles, for the tests that watch them go.
    #[cfg(test)]
    pub(crate) fn needle_addresses(&self) -> Vec<*const u8> {
        self.needles
            .iter()
            .map(|needle| needle.secret_bytes().as_ptr())
            .collect()
    }
}

/// **`text` with every `needle` replaced by [`REDACTED`]**, built in one allocation of the
/// size it needs, so no grown copy of `text` is left behind.
fn redact(text: &str, needle: &str) -> String {
    let found = text.matches(needle).count();
    let mut out =
        String::with_capacity(text.len() - found * needle.len() + found * REDACTED.len());
    let mut rest = text;
    while let Some(at) = rest.find(needle) {
        out.push_str(&rest[..at]);
        out.push_str(REDACTED);
        rest = &rest[at + needle.len()..];
    }
    out.push_str(rest);
    out
}

/// **`value` as an IMAP quoted string carries it**, the quotes left off: `"` and `\` each
/// after a `\` (how `mail_imap.rs`'s `push_quoted` writes `LOGIN`'s arguments), in a wiping
/// owner of its exact size.
fn quoted_form(value: &[u8]) -> SecretBytes {
    let escapes = value
        .iter()
        .filter(|byte| matches!(byte, b'"' | b'\\'))
        .count();
    let mut out = SecretBytes::with_room(value.len() + escapes);
    for byte in value {
        if matches!(byte, b'"' | b'\\') {
            out.append_secret(b"\\");
        }
        out.append_secret(std::slice::from_ref(byte));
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
