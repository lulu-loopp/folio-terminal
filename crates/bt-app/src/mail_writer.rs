//! **A plain-text message, written once and frozen** (MCN §5, *Frozen on the card*; §6.1, "a
//! small message writer for a plain text mail").
//!
//! [`SendRecord::freeze`] writes the whole message from a [`MailDraft`] — its headers, its
//! body, its envelope — before the card is shown. The card is rendered from the record
//! ([`SendRecord::recipients_shown`], [`SendRecord::subject_shown`],
//! [`SendRecord::first_lines_shown`]) and the record is what runs: the SMTP client sends
//! [`SendRecord::message_bytes`] and nothing else, and checks the record's account against
//! the account it sends with (`mail_smtp.rs`). The record has no setter.
//!
//! **No header can be injected.** A subject or a display name with a line break, a NUL or
//! another control character is refused, not cleaned; an address is a plain
//! `local@domain` of ASCII (a quoted local part, a comment, an angle bracket or a comma is
//! refused). Words outside ASCII are RFC 2047 encoded words in UTF-8; the body is UTF-8,
//! `7bit` when it is ASCII with short lines and `base64` otherwise, so the whole message is
//! ASCII and needs no `8BITMIME` or `SMTPUTF8` of the server.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;

use super::MailAccountKey;

/// **The most recipients one message names**, To, Cc and Bcc together.
pub(crate) const RECIPIENTS_CEILING: usize = 100;

/// **The longest subject**, in characters.
pub(crate) const SUBJECT_CEILING: usize = 1000;

/// **The longest body**, in bytes.
pub(crate) const BODY_CEILING: usize = 4 * 1024 * 1024;

/// The longest line a `7bit` body may have (RFC 5322 §2.1.1).
const LINE_LIMIT: usize = 998;

/// **An address, and the name shown with it.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailAddress {
    /// The name shown, if any.
    pub name: Option<String>,
    /// `local@domain`.
    pub address: String,
}

/// **The message a reply answers**: its headers as they were read
/// ([`super::model::MailHeaders`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ReplyThread {
    /// Its `Message-ID`.
    pub message_id: String,
    /// Its `References`.
    pub references: String,
}

/// **What the caller asks to send.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailDraft {
    /// The sender: the account's own address.
    pub from: MailAddress,
    /// `To`.
    pub to: Vec<MailAddress>,
    /// `Cc`.
    pub cc: Vec<MailAddress>,
    /// Bcc: in the envelope, never in a header.
    pub bcc: Vec<MailAddress>,
    /// The subject.
    pub subject: String,
    /// The body, plain text.
    pub body: String,
    /// The message replied to, for a reply.
    pub replying_to: Option<ReplyThread>,
}

/// **Why a draft could not be frozen.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DraftRefused {
    /// No recipient at all.
    NoRecipient,
    /// More than [`RECIPIENTS_CEILING`].
    TooManyRecipients,
    /// An address this writer does not send to.
    Address(String),
    /// A line break or another control character where a header would carry it.
    ControlCharacter(&'static str),
    /// A subject or a body past its ceiling.
    TooLong(&'static str),
    /// A message id that would not be one header's.
    ReplyThread,
}

impl std::fmt::Display for DraftRefused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NoRecipient => f.write_str("the message has no recipient"),
            Self::TooManyRecipients => write!(
                f,
                "the message has more than {RECIPIENTS_CEILING} recipients"
            ),
            Self::Address(address) => write!(f, "{address} is not an address this can send to"),
            Self::ControlCharacter(field) => {
                write!(f, "{field} holds a line break or a control character")
            }
            Self::TooLong(field) => write!(f, "{field} is too long"),
            Self::ReplyThread => {
                f.write_str("the message replied to has a Message-ID that is not one")
            }
        }
    }
}

/// **One send, frozen**: made before the card is shown, rendered on the card, and run as it
/// is. No field changes after [`SendRecord::freeze`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SendRecord {
    operation: String,
    account: MailAccountKey,
    sender: String,
    recipients: Vec<String>,
    subject: String,
    first_lines: String,
    message: Vec<u8>,
}

impl SendRecord {
    /// **Write the message and freeze it**: for `account`, under the operation id
    /// `operation`, dated `sent_at`, with `unique` bits in its `Message-ID`.
    ///
    /// # Errors
    ///
    /// [`DraftRefused`]: nothing is written for a draft that would inject a header, name no
    /// recipient, or pass a ceiling.
    pub(crate) fn freeze(
        operation: &str,
        account: &MailAccountKey,
        draft: &MailDraft,
        sent_at: SystemTime,
        unique: u128,
    ) -> Result<Self, DraftRefused> {
        if draft.subject.chars().count() > SUBJECT_CEILING {
            return Err(DraftRefused::TooLong("the subject"));
        }
        if draft.body.len() > BODY_CEILING {
            return Err(DraftRefused::TooLong("the body"));
        }
        if draft.subject.chars().any(char::is_control) {
            return Err(DraftRefused::ControlCharacter("the subject"));
        }
        let sender = checked_address(&draft.from)?;
        let mut recipients: Vec<String> = Vec::new();
        for address in draft.to.iter().chain(&draft.cc).chain(&draft.bcc) {
            let address = checked_address(address)?;
            if !recipients
                .iter()
                .any(|listed| listed.eq_ignore_ascii_case(&address))
            {
                recipients.push(address);
            }
        }
        if recipients.is_empty() {
            return Err(DraftRefused::NoRecipient);
        }
        if recipients.len() > RECIPIENTS_CEILING {
            return Err(DraftRefused::TooManyRecipients);
        }
        let domain = sender.rsplit('@').next().unwrap_or_default();
        let mut head = String::new();
        head.push_str(&format!("Date: {}\r\n", rfc5322_date(sent_at)));
        head.push_str(&format!(
            "From: {}\r\n",
            address_list(std::slice::from_ref(&draft.from))?
        ));
        if !draft.to.is_empty() {
            head.push_str(&format!("To: {}\r\n", address_list(&draft.to)?));
        }
        if !draft.cc.is_empty() {
            head.push_str(&format!("Cc: {}\r\n", address_list(&draft.cc)?));
        }
        head.push_str(&format!("Subject: {}\r\n", header_words(&draft.subject)));
        head.push_str(&format!("Message-ID: <{unique:032x}@{domain}>\r\n"));
        if let Some(thread) = &draft.replying_to {
            let id = thread.message_id.trim();
            let references = thread.references.trim();
            let plain = |value: &str| {
                value.is_ascii() && !value.chars().any(|character| character.is_ascii_control())
            };
            if !(id.starts_with('<') && id.ends_with('>') && plain(id) && plain(references)) {
                return Err(DraftRefused::ReplyThread);
            }
            head.push_str(&format!("In-Reply-To: {id}\r\n"));
            let chain = if references.is_empty() {
                id.to_owned()
            } else {
                format!("{references} {id}")
            };
            head.push_str("References:");
            for reference in chain.split_ascii_whitespace() {
                head.push_str(&format!("\r\n {reference}"));
            }
            head.push_str("\r\n");
        }
        head.push_str("MIME-Version: 1.0\r\n");
        head.push_str("Content-Type: text/plain; charset=UTF-8\r\n");
        let body = crlf_lines(&draft.body);
        let seven_bit = body.is_ascii()
            && !body.contains('\0')
            && body.split("\r\n").all(|line| line.len() <= LINE_LIMIT);
        let mut message = head.into_bytes();
        if seven_bit {
            message.extend_from_slice(b"Content-Transfer-Encoding: 7bit\r\n\r\n");
            message.extend_from_slice(body.as_bytes());
        } else {
            message.extend_from_slice(b"Content-Transfer-Encoding: base64\r\n\r\n");
            let encoded = BASE64.encode(body.as_bytes());
            for line in encoded.as_bytes().chunks(76) {
                message.extend_from_slice(line);
                message.extend_from_slice(b"\r\n");
            }
        }
        if !message.ends_with(b"\r\n") {
            message.extend_from_slice(b"\r\n");
        }
        let first_lines = draft
            .body
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .take(3)
            .collect::<Vec<_>>()
            .join("\n")
            .chars()
            .take(300)
            .collect();
        Ok(Self {
            operation: operation.to_owned(),
            account: account.clone(),
            sender,
            recipients,
            subject: draft.subject.clone(),
            first_lines,
            message,
        })
    }

    /// The operation id it was frozen under.
    pub(crate) fn operation_id(&self) -> &str {
        &self.operation
    }

    /// The account, and its generation, it was frozen for.
    pub(crate) fn account_key(&self) -> &MailAccountKey {
        &self.account
    }

    /// The envelope's sender.
    pub(crate) fn envelope_sender(&self) -> &str {
        &self.sender
    }

    /// The envelope's recipients: To, Cc and Bcc, each once. What the card names.
    pub(crate) fn recipients_shown(&self) -> &[String] {
        &self.recipients
    }

    /// The subject, as the card shows it.
    pub(crate) fn subject_shown(&self) -> &str {
        &self.subject
    }

    /// The body's first lines, as the card shows them.
    pub(crate) fn first_lines_shown(&self) -> &str {
        &self.first_lines
    }

    /// **The whole message as it will be sent**, headers and body, `\r\n` line ends.
    pub(crate) fn message_bytes(&self) -> &[u8] {
        &self.message
    }
}

/// **An address, checked**: `local@domain`, a dot-atom of ASCII on the left and host labels
/// on the right; its display name holds no control character.
fn checked_address(address: &MailAddress) -> Result<String, DraftRefused> {
    if address
        .name
        .as_deref()
        .is_some_and(|name| name.chars().any(char::is_control))
    {
        return Err(DraftRefused::ControlCharacter("a name"));
    }
    let text = address.address.trim();
    let refused = || {
        DraftRefused::Address(
            address
                .address
                .chars()
                .filter(|c| !c.is_control())
                .collect(),
        )
    };
    let (local, domain) = text.rsplit_once('@').ok_or_else(refused)?;
    let atext = |byte: u8| byte.is_ascii_alphanumeric() || b"!#$%&'*+-/=?^_`{|}~".contains(&byte);
    let local_ok = !local.is_empty()
        && local.len() <= 64
        && local
            .split('.')
            .all(|atom| !atom.is_empty() && atom.bytes().all(atext));
    let domain_ok = !domain.is_empty()
        && domain.len() <= 253
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= 63
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        });
    if local_ok && domain_ok && text.len() <= 254 {
        Ok(text.to_owned())
    } else {
        Err(refused())
    }
}

/// **An address header's value**: each address with its name, folded one to a line.
fn address_list(addresses: &[MailAddress]) -> Result<String, DraftRefused> {
    let mut written = Vec::with_capacity(addresses.len());
    for address in addresses {
        let checked = checked_address(address)?;
        written.push(match address.name.as_deref().map(str::trim) {
            Some(name) if !name.is_empty() => format!("{} <{checked}>", display_name(name)),
            _ => checked,
        });
    }
    Ok(written.join(",\r\n "))
}

/// **A display name as a header carries it**: as it is when it is plain ASCII words, quoted
/// when it holds a special character, encoded words when it is not ASCII.
fn display_name(name: &str) -> String {
    if !name.is_ascii() {
        return header_words(name);
    }
    let plain = name
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b" !#$%&'*+-/=?^_`{|}~".contains(&byte));
    if plain && !name.contains("=?") {
        return name.to_owned();
    }
    let mut quoted = String::with_capacity(name.len() + 2);
    quoted.push('"');
    for character in name.chars() {
        if matches!(character, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

/// **Unstructured header text** (a subject): as it is when it is ASCII and short and could
/// not be read as an encoded word; otherwise RFC 2047 `B` words in UTF-8, each at most 75
/// characters, never splitting a character, one to a folded line.
fn header_words(text: &str) -> String {
    if text.is_ascii() && text.len() <= 900 && !text.contains("=?") {
        return text.to_owned();
    }
    // `=?UTF-8?B?` and `?=` take 12 of an encoded word's 75; 45 bytes are 60 in base64.
    const CHUNK: usize = 45;
    let mut words = Vec::new();
    let mut chunk = String::new();
    for character in text.chars() {
        if chunk.len() + character.len_utf8() > CHUNK {
            words.push(format!("=?UTF-8?B?{}?=", BASE64.encode(chunk.as_bytes())));
            chunk.clear();
        }
        chunk.push(character);
    }
    if !chunk.is_empty() || words.is_empty() {
        words.push(format!("=?UTF-8?B?{}?=", BASE64.encode(chunk.as_bytes())));
    }
    words.join("\r\n ")
}

/// Text with every line end made `\r\n`.
fn crlf_lines(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 32);
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\r' => {
                if characters.peek() == Some(&'\n') {
                    characters.next();
                }
                out.push_str("\r\n");
            }
            '\n' => out.push_str("\r\n"),
            other => out.push(other),
        }
    }
    out
}

/// **A time as RFC 5322 writes a date**, in UTC: `Thu, 3 Dec 2026 10:00:00 +0000`.
fn rfc5322_date(at: SystemTime) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let seconds = at.duration_since(UNIX_EPOCH).map_or(0, |since| {
        i64::try_from(since.as_secs()).unwrap_or(i64::MAX)
    });
    let days = seconds.div_euclid(86_400);
    let of_day = seconds.rem_euclid(86_400);
    let (year, month, day) = crate::seed::civil_from_days(days);
    let weekday = DAYS[usize::try_from(days.rem_euclid(7)).unwrap_or(0)];
    let month = MONTHS[usize::try_from(month - 1).unwrap_or(0).min(11)];
    format!(
        "{weekday}, {day} {month} {year} {:02}:{:02}:{:02} +0000",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn account() -> MailAccountKey {
        MailAccountKey {
            id: "mail-1".to_owned(),
            generation: 3,
        }
    }

    fn to(address: &str) -> MailAddress {
        MailAddress {
            name: None,
            address: address.to_owned(),
        }
    }

    fn draft() -> MailDraft {
        MailDraft {
            from: MailAddress {
                name: Some("Wei Example".to_owned()),
                address: "sender@example.com".to_owned(),
            },
            to: vec![to("one@example.org")],
            cc: vec![],
            bcc: vec![to("hidden@example.org")],
            subject: "Hello".to_owned(),
            body: "First line\n.leading dot\nlast".to_owned(),
            replying_to: None,
        }
    }

    /// 2026-12-03 10:00:00 UTC.
    fn at() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_796_292_000)
    }

    /// RED — **the frozen message is the whole of what is sent**: its date, its headers, a
    /// Bcc in the envelope and never in a header, a `7bit` body with `\r\n` line ends.
    #[test]
    fn a_plain_message_is_written_whole_and_bcc_stays_in_the_envelope() {
        let record = SendRecord::freeze("op-1", &account(), &draft(), at(), 0xAB).unwrap();
        let text = String::from_utf8(record.message_bytes().to_vec()).unwrap();
        assert_eq!(
            text,
            "Date: Thu, 3 Dec 2026 10:00:00 +0000\r\n\
From: Wei Example <sender@example.com>\r\n\
To: one@example.org\r\n\
Subject: Hello\r\n\
Message-ID: <000000000000000000000000000000ab@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: text/plain; charset=UTF-8\r\n\
Content-Transfer-Encoding: 7bit\r\n\
\r\n\
First line\r\n.leading dot\r\nlast\r\n"
        );
        assert_eq!(
            record.recipients_shown(),
            [
                "one@example.org".to_owned(),
                "hidden@example.org".to_owned()
            ]
        );
        assert_eq!(record.envelope_sender(), "sender@example.com");
        assert_eq!(record.first_lines_shown(), "First line\n.leading dot\nlast");
        assert!(!text.contains("hidden@example.org"));
    }

    /// RED — **words outside ASCII are encoded words** that read back as written, each at
    /// most 75 characters, and the body is base64.
    #[test]
    fn non_ascii_headers_are_encoded_words_and_read_back() {
        let mut draft = draft();
        draft.subject = "周报：本周进度与下周计划，请查收附件中的详细说明".to_owned();
        draft.from.name = Some("张三".to_owned());
        draft.body = "你好".to_owned();
        let record = SendRecord::freeze("op-2", &account(), &draft, at(), 1).unwrap();
        let bytes = record.message_bytes();
        assert!(bytes.is_ascii());
        let read = crate::mail_connector::model::message_of(None, bytes, false);
        assert_eq!(read.headers.subject, draft.subject);
        assert_eq!(read.headers.from, "张三 <sender@example.com>");
        assert_eq!(read.text.unwrap().text, "你好");
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        for word in text.split(|c: char| c.is_ascii_whitespace()) {
            if word.starts_with("=?") {
                assert!(word.len() <= 75, "{word}");
            }
        }
    }

    /// RED — **a header cannot be injected**: a subject or a name with a line break, and an
    /// address with a comma, an angle bracket or a line break, are refused, not cleaned.
    ///
    /// MUTATION: drop the subject's control-character check — the injected `Bcc:` header
    /// is written into the message.
    #[test]
    fn a_header_cannot_be_injected() {
        let mut injected = draft();
        injected.subject = "Hi\r\nBcc: victim@example.org".to_owned();
        assert_eq!(
            SendRecord::freeze("op", &account(), &injected, at(), 1),
            Err(DraftRefused::ControlCharacter("the subject"))
        );
        let mut named = draft();
        named.from.name = Some("A\nB".to_owned());
        assert_eq!(
            SendRecord::freeze("op", &account(), &named, at(), 1),
            Err(DraftRefused::ControlCharacter("a name"))
        );
        for bad in [
            "a@example.org, b@example.org",
            "<a@example.org>",
            "a@example.org\r\nRCPT TO:<b@example.org>",
            "\"quoted\"@example.org",
            "no-at-sign",
            "a..b@example.org",
            "a@bad_label.example.org",
        ] {
            let mut addressed = draft();
            addressed.to = vec![to(bad)];
            assert!(
                matches!(
                    SendRecord::freeze("op", &account(), &addressed, at(), 1),
                    Err(DraftRefused::Address(_))
                ),
                "{bad:?}"
            );
        }
        let mut nobody = draft();
        nobody.to.clear();
        nobody.bcc.clear();
        assert_eq!(
            SendRecord::freeze("op", &account(), &nobody, at(), 1),
            Err(DraftRefused::NoRecipient)
        );
    }

    /// A reply threads on the message it answers.
    #[test]
    fn a_reply_threads_on_its_message() {
        let mut reply = draft();
        reply.replying_to = Some(ReplyThread {
            message_id: "<b@example.org>".to_owned(),
            references: "<a@example.org>".to_owned(),
        });
        let record = SendRecord::freeze("op", &account(), &reply, at(), 1).unwrap();
        let text = String::from_utf8(record.message_bytes().to_vec()).unwrap();
        assert!(text.contains("In-Reply-To: <b@example.org>\r\n"));
        assert!(text.contains("References:\r\n <a@example.org>\r\n <b@example.org>\r\n"));
        reply.replying_to = Some(ReplyThread {
            message_id: "<b@example.org>\r\nBcc: x@example.org".to_owned(),
            references: String::new(),
        });
        assert_eq!(
            SendRecord::freeze("op", &account(), &reply, at(), 1),
            Err(DraftRefused::ReplyThread)
        );
    }
}
