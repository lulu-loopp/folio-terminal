//! **A message as a reader sees it**: its headers decoded, its `text/plain` and `text/html`
//! parts as text, its attachments named and never opened.
//!
//! The reading is RFC 5322 (headers, folding), RFC 2045–2047 (MIME parts, the
//! `quoted-printable` and `base64` transfer encodings, encoded words in headers) and
//! RFC 2231 (encoded parameter values, an attachment's name). The charsets read are UTF-8,
//! ASCII, ISO-8859-1 and GBK (with GB2312 and GB18030, through the system:
//! `bt_platform::legacy_charsets`); text in any other charset is read as UTF-8 and marked
//! [`MailText::lossy`], never refused. No package is added for any of it (MCN §6.1).
//!
//! Every walk is bounded: [`DEPTH_CEILING`] nested multiparts, [`PARTS_CEILING`] parts,
//! [`HEADER_FIELDS_CEILING`] header fields, [`TEXT_CEILING`] characters of text. What is
//! past a ceiling is left unread and the message says it was cut.

use base64::Engine as _;

/// **The deepest multiparts nest** before the rest is left unread.
pub(crate) const DEPTH_CEILING: usize = 8;

/// **The most parts one message is read for.**
pub(crate) const PARTS_CEILING: usize = 256;

/// **The most header fields one part is read for.**
pub(crate) const HEADER_FIELDS_CEILING: usize = 1000;

/// **The most characters of text** (plain and HTML each) one message gives.
pub(crate) const TEXT_CEILING: usize = 1024 * 1024;

/// **The most characters of a summary's snippet.**
pub(crate) const SNIPPET_CEILING: usize = 200;

/// **A message's headers**, decoded; an absent header is empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct MailHeaders {
    /// `From`.
    pub from: String,
    /// `To`.
    pub to: String,
    /// `Cc`.
    pub cc: String,
    /// `Subject`.
    pub subject: String,
    /// `Date`, as the sender wrote it.
    pub date: String,
    /// `Message-ID`, as written: what a reply threads on.
    pub message_id: String,
    /// `In-Reply-To`, as written.
    pub in_reply_to: String,
    /// `References`, as written.
    pub references: String,
}

/// **Text read from a part.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailText {
    /// The text.
    pub text: String,
    /// The charset its part named (lower-cased; `us-ascii` when it named none).
    pub charset: String,
    /// Whether some of it could not be read in that charset and stands as replacement
    /// characters.
    pub lossy: bool,
}

/// **An attachment, by name only**: its bytes are never decoded or opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AttachmentName {
    /// Its file name, or a word for what it is when it has none.
    pub name: String,
    /// Its media type, lower-cased.
    pub media_type: String,
    /// How many bytes it takes in the message, encoded.
    pub encoded_bytes: usize,
}

/// **One message, read.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailMessage {
    /// Its UID in the mailbox it was read from.
    pub uid: Option<u32>,
    /// Its headers.
    pub headers: MailHeaders,
    /// Its plain text (every inline `text/plain` part, in order).
    pub text: Option<MailText>,
    /// Its HTML, as text (every inline `text/html` part, in order).
    pub html: Option<MailText>,
    /// Its attachments, named.
    pub attachments: Vec<AttachmentName>,
    /// **Whether the message was cut**: fetched only up to a ceiling, or past a ceiling of
    /// this reading.
    pub truncated: bool,
}

/// **What a search shows of one message.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MailSummary {
    /// Its UID.
    pub uid: u32,
    /// `From`, decoded.
    pub from: String,
    /// `Subject`, decoded.
    pub subject: String,
    /// `Date`, as written.
    pub date: String,
    /// The first words of its text.
    pub snippet: String,
    /// Whether it carries attachments (that the part fetched shows).
    pub has_attachments: bool,
    /// **Whether only its start was fetched**: the summary is made from that start, so an
    /// attachment or text past it is not in it.
    pub cut: bool,
}

/// **A message read from its bytes**; `cut` says the bytes are only its start.
pub(crate) fn message_of(uid: Option<u32>, bytes: &[u8], cut: bool) -> MailMessage {
    let (head, _) = split_head(bytes);
    let fields = header_fields(head);
    let field = |name: &str| {
        first_field(&fields, name)
            .map(decode_header_value)
            .unwrap_or_default()
    };
    let raw = |name: &str| {
        first_field(&fields, name)
            .map(|value| String::from_utf8_lossy(value).trim().to_owned())
            .unwrap_or_default()
    };
    let headers = MailHeaders {
        from: field("from"),
        to: field("to"),
        cc: field("cc"),
        subject: field("subject"),
        date: raw("date"),
        message_id: raw("message-id"),
        in_reply_to: raw("in-reply-to"),
        references: raw("references"),
    };
    let mut walk = Walk {
        text: None,
        html: None,
        attachments: Vec::new(),
        parts: 0,
        cut,
    };
    walk_part(bytes, 0, &mut walk);
    MailMessage {
        uid,
        headers,
        text: walk.text,
        html: walk.html,
        attachments: walk.attachments,
        truncated: walk.cut,
    }
}

/// **A search's summary of a message** from its first bytes.
pub(crate) fn summary_of(uid: u32, bytes: &[u8], cut: bool) -> MailSummary {
    let message = message_of(Some(uid), bytes, cut);
    let snippet = match (&message.text, &message.html) {
        (Some(text), _) => snippet_of(&text.text),
        (None, Some(html)) => snippet_of(&without_tags(&html.text)),
        (None, None) => String::new(),
    };
    MailSummary {
        uid,
        from: message.headers.from,
        subject: message.headers.subject,
        date: message.headers.date,
        snippet,
        has_attachments: !message.attachments.is_empty(),
        cut: message.truncated,
    }
}

/// The first words of `text`, its runs of white space made one space.
fn snippet_of(text: &str) -> String {
    text.split_whitespace()
        .flat_map(|word| [" ", word])
        .skip(1)
        .collect::<String>()
        .chars()
        .take(SNIPPET_CEILING)
        .collect()
}

/// HTML with its tags taken out, for a snippet only.
fn without_tags(html: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for character in html.chars() {
        match character {
            '<' => inside = true,
            '>' if inside => {
                inside = false;
                out.push(' ');
            }
            _ if !inside => out.push(character),
            _ => {}
        }
    }
    out
}

/// What a walk over a message's parts gathers.
struct Walk {
    text: Option<MailText>,
    html: Option<MailText>,
    attachments: Vec<AttachmentName>,
    parts: usize,
    cut: bool,
}

/// **A part's header block and its body**, split at the first empty line. A part with no
/// empty line is all header (a message cut inside its headers).
fn split_head(bytes: &[u8]) -> (&[u8], &[u8]) {
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        if rest.starts_with(b"\r\n") {
            return (&bytes[..at], &bytes[at + 2..]);
        }
        if rest.starts_with(b"\n") {
            return (&bytes[..at], &bytes[at + 1..]);
        }
        match rest.iter().position(|byte| *byte == b'\n') {
            Some(end) => at += end + 1,
            None => break,
        }
    }
    (bytes, &[])
}

/// **A header block's fields**, unfolded: a line that starts with white space continues
/// the one before it. At most [`HEADER_FIELDS_CEILING`].
fn header_fields(head: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut fields: Vec<(String, Vec<u8>)> = Vec::new();
    for line in head.split(|byte| *byte == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.is_empty() {
            continue;
        }
        if matches!(line[0], b' ' | b'\t') {
            if let Some((_, value)) = fields.last_mut() {
                value.extend_from_slice(line);
            }
            continue;
        }
        if fields.len() == HEADER_FIELDS_CEILING {
            break;
        }
        if let Some(colon) = line.iter().position(|byte| *byte == b':') {
            let name = String::from_utf8_lossy(&line[..colon])
                .trim()
                .to_ascii_lowercase();
            fields.push((name, line[colon + 1..].to_vec()));
        }
    }
    fields
}

/// The first field named `name` (lower-case).
fn first_field<'a>(fields: &'a [(String, Vec<u8>)], name: &str) -> Option<&'a [u8]> {
    fields
        .iter()
        .find(|(field, _)| field == name)
        .map(|(_, value)| value.as_slice())
}

/// **A media type and its parameters**: `text/plain; charset="utf-8"` →
/// (`text/plain`, [(`charset`, `utf-8`)]), names lower-cased, quoted values unquoted.
fn media_and_parameters(value: &[u8]) -> (String, Vec<(String, Vec<u8>)>) {
    let mut pieces = split_parameters(value).into_iter();
    let media = pieces
        .next()
        .map(|media| String::from_utf8_lossy(&media).trim().to_ascii_lowercase())
        .unwrap_or_default();
    let parameters = pieces
        .filter_map(|piece| {
            let equals = piece.iter().position(|byte| *byte == b'=')?;
            let name = String::from_utf8_lossy(&piece[..equals])
                .trim()
                .to_ascii_lowercase();
            Some((name, unquoted(&piece[equals + 1..])))
        })
        .collect();
    (media, parameters)
}

/// A header value split at its `;`s, outside quoted strings.
fn split_parameters(value: &[u8]) -> Vec<Vec<u8>> {
    let mut pieces = Vec::new();
    let mut piece = Vec::new();
    let mut quoted = false;
    let mut escaped = false;
    for byte in value {
        if escaped {
            piece.push(*byte);
            escaped = false;
            continue;
        }
        match byte {
            b'\\' if quoted => {
                piece.push(*byte);
                escaped = true;
            }
            b'"' => {
                piece.push(*byte);
                quoted = !quoted;
            }
            b';' if !quoted => pieces.push(std::mem::take(&mut piece)),
            _ => piece.push(*byte),
        }
    }
    pieces.push(piece);
    pieces
}

/// A parameter's value, trimmed and unquoted.
fn unquoted(value: &[u8]) -> Vec<u8> {
    let value = value.trim_ascii();
    let Some(inner) = value
        .strip_prefix(b"\"")
        .and_then(|inner| inner.strip_suffix(b"\""))
    else {
        return value.to_vec();
    };
    let mut out = Vec::with_capacity(inner.len());
    let mut escaped = false;
    for byte in inner {
        if escaped || *byte != b'\\' {
            out.push(*byte);
            escaped = false;
        } else {
            escaped = true;
        }
    }
    out
}

/// **A parameter's value by name**: plain (with any encoded words in it decoded), or
/// RFC 2231's `name*` and `name*0*`, `name*1*`, … sections, joined and decoded.
fn parameter(parameters: &[(String, Vec<u8>)], name: &str) -> Option<String> {
    if let Some((_, value)) = parameters.iter().find(|(key, _)| key == name) {
        return Some(decode_header_value(value));
    }
    let mut sections: Vec<(usize, bool, &[u8])> = Vec::new();
    for (key, value) in parameters {
        let Some(rest) = key
            .strip_prefix(name)
            .and_then(|rest| rest.strip_prefix('*'))
        else {
            continue;
        };
        let (number, extended) = match rest.strip_suffix('*') {
            Some(number) => (number, true),
            None if rest.is_empty() => ("0", true),
            None => (rest, false),
        };
        let Ok(number) = number.parse::<usize>() else {
            continue;
        };
        sections.push((number, extended, value));
    }
    if sections.is_empty() {
        return None;
    }
    sections.sort_by_key(|(number, _, _)| *number);
    let mut charset = String::new();
    let mut bytes = Vec::new();
    for (index, (_, extended, value)) in sections.iter().enumerate() {
        let mut value: &[u8] = value;
        if *extended && index == 0 {
            // `charset'language'value`.
            let mut parts = value.splitn(3, |byte| *byte == b'\'');
            if let (Some(named), Some(_), Some(rest)) = (parts.next(), parts.next(), parts.next()) {
                charset = String::from_utf8_lossy(named).to_ascii_lowercase();
                value = rest;
            }
        }
        if *extended {
            bytes.extend(percent_decoded(value));
        } else {
            bytes.extend_from_slice(value);
        }
    }
    Some(decode_charset(&bytes, &charset).0)
}

/// `%XX` decoded; a `%` not followed by two hex digits stands as it is.
fn percent_decoded(value: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(value.len());
    let mut at = 0;
    while at < value.len() {
        if value[at] == b'%'
            && let Some(byte) = value.get(at + 1..at + 3).and_then(hex_byte)
        {
            out.push(byte);
            at += 3;
            continue;
        }
        out.push(value[at]);
        at += 1;
    }
    out
}

/// Two hex digits as a byte.
fn hex_byte(pair: &[u8]) -> Option<u8> {
    let text = std::str::from_utf8(pair).ok()?;
    u8::from_str_radix(text, 16).ok()
}

/// **A part, walked**: a multipart's parts in turn, a text part read, anything else named.
fn walk_part(bytes: &[u8], depth: usize, walk: &mut Walk) {
    if walk.parts == PARTS_CEILING {
        walk.cut = true;
        return;
    }
    walk.parts += 1;
    let (head, body) = split_head(bytes);
    let fields = header_fields(head);
    let (media, parameters) = first_field(&fields, "content-type").map_or_else(
        || ("text/plain".to_owned(), Vec::new()),
        media_and_parameters,
    );
    let media = if media.contains('/') {
        media
    } else {
        "text/plain".to_owned()
    };
    if media.starts_with("multipart/") {
        let Some(boundary) = parameter(&parameters, "boundary").filter(|b| !b.is_empty()) else {
            return;
        };
        if depth + 1 > DEPTH_CEILING {
            walk.cut = true;
            return;
        }
        let (parts, closed) = multipart_bodies(body, boundary.as_bytes());
        if !closed {
            walk.cut = true;
        }
        for part in parts {
            walk_part(part, depth + 1, walk);
        }
        return;
    }
    let disposition = first_field(&fields, "content-disposition").map(media_and_parameters);
    let attached = disposition
        .as_ref()
        .is_some_and(|(kind, _)| kind == "attachment");
    let file_name = disposition
        .as_ref()
        .and_then(|(_, parameters)| parameter(parameters, "filename"))
        .or_else(|| parameter(&parameters, "name"));
    let is_text = media == "text/plain" || media == "text/html";
    if is_text && !attached && file_name.is_none() {
        let encoding = first_field(&fields, "content-transfer-encoding")
            .map(|value| String::from_utf8_lossy(value).trim().to_ascii_lowercase())
            .unwrap_or_default();
        let decoded = transfer_decoded(body, &encoding);
        let charset = parameter(&parameters, "charset")
            .map(|charset| charset.trim().to_ascii_lowercase())
            .unwrap_or_else(|| "us-ascii".to_owned());
        let (text, lossy) = decode_charset(&decoded, &charset);
        let slot = if media == "text/plain" {
            &mut walk.text
        } else {
            &mut walk.html
        };
        add_text(slot, text, charset, lossy, &mut walk.cut);
        return;
    }
    let name = file_name.unwrap_or_else(|| {
        if media == "message/rfc822" {
            "forwarded message".to_owned()
        } else {
            format!("unnamed {media}")
        }
    });
    walk.attachments.push(AttachmentName {
        name,
        media_type: media,
        encoded_bytes: body.len(),
    });
}

/// Text appended to what a slot holds, up to [`TEXT_CEILING`] characters.
fn add_text(
    slot: &mut Option<MailText>,
    text: String,
    charset: String,
    lossy: bool,
    cut: &mut bool,
) {
    let held = slot.get_or_insert_with(|| MailText {
        text: String::new(),
        charset,
        lossy: false,
    });
    held.lossy |= lossy;
    if !held.text.is_empty() {
        held.text.push_str("\n\n");
    }
    let room = TEXT_CEILING.saturating_sub(held.text.chars().count());
    if text.chars().count() > room {
        held.text.extend(text.chars().take(room));
        *cut = true;
    } else {
        held.text.push_str(&text);
    }
}

/// **A multipart body's parts** between its `--boundary` lines, and whether its closing
/// `--boundary--` came. The preamble and the epilogue are not parts.
fn multipart_bodies<'a>(body: &'a [u8], boundary: &[u8]) -> (Vec<&'a [u8]>, bool) {
    let mut parts = Vec::new();
    let mut part_start: Option<usize> = None;
    let mut line_start = 0;
    while line_start <= body.len() {
        let line_end = body[line_start..]
            .iter()
            .position(|byte| *byte == b'\n')
            .map_or(body.len(), |end| line_start + end);
        let line = &body[line_start..line_end];
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if let Some(rest) = line
            .strip_prefix(b"--")
            .and_then(|rest| rest.strip_prefix(boundary))
        {
            let closing = rest.starts_with(b"--");
            if closing || rest.trim_ascii().is_empty() {
                if let Some(start) = part_start {
                    // The line break before a boundary belongs to the boundary.
                    let mut end = line_start;
                    if end > start && body[end - 1] == b'\n' {
                        end -= 1;
                    }
                    if end > start && body[end - 1] == b'\r' {
                        end -= 1;
                    }
                    parts.push(&body[start..end.max(start)]);
                }
                if closing {
                    return (parts, true);
                }
                part_start = Some((line_end + 1).min(body.len()));
            }
        }
        if line_end == body.len() {
            break;
        }
        line_start = line_end + 1;
    }
    if let Some(start) = part_start {
        parts.push(&body[start..]);
    }
    (parts, false)
}

/// **A body with its transfer encoding undone**: `quoted-printable` and `base64`
/// decoded, `7bit`, `8bit`, `binary` and anything unknown left as they are.
fn transfer_decoded(body: &[u8], encoding: &str) -> Vec<u8> {
    match encoding {
        "quoted-printable" => quoted_printable_decoded(body),
        "base64" => base64_decoded(body),
        _ => body.to_vec(),
    }
}

/// **Quoted-printable undone** (RFC 2045 §6.7): `=XX` a byte, `=` at a line's end a soft
/// break, a `=` that is neither kept as it is.
fn quoted_printable_decoded(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(body.len());
    let mut at = 0;
    while at < body.len() {
        if body[at] == b'=' {
            let rest = &body[at + 1..];
            if rest.starts_with(b"\r\n") {
                at += 3;
                continue;
            }
            if rest.starts_with(b"\n") {
                at += 2;
                continue;
            }
            if let Some(byte) = rest.get(..2).and_then(hex_byte) {
                out.push(byte);
                at += 3;
                continue;
            }
        }
        out.push(body[at]);
        at += 1;
    }
    out
}

/// **Base64 undone, leniently**: white space and other bytes outside the alphabet skipped,
/// padding optional, and a cut-off last group dropped.
fn base64_decoded(body: &[u8]) -> Vec<u8> {
    let mut clean: Vec<u8> = body
        .iter()
        .copied()
        .filter(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/'))
        .collect();
    if clean.len() % 4 == 1 {
        clean.pop();
    }
    let engine = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::GeneralPurposeConfig::new()
            .with_decode_padding_mode(base64::engine::DecodePaddingMode::RequireNone)
            .with_decode_allow_trailing_bits(true),
    );
    engine.decode(&clean).unwrap_or_default()
}

/// **Bytes in `charset`, as text**, and whether some of them stand as replacement
/// characters.
pub(crate) fn decode_charset(bytes: &[u8], charset: &str) -> (String, bool) {
    let label = charset.trim().trim_matches('"').to_ascii_lowercase();
    match label.as_str() {
        "iso-8859-1" | "iso8859-1" | "iso_8859-1" | "latin1" | "latin-1" | "l1" | "cp819"
        | "ibm819" => (bytes.iter().map(|byte| char::from(*byte)).collect(), false),
        "gbk" | "gb2312" | "gb18030" | "x-gbk" | "cp936" | "euc-cn" | "csgb2312"
        | "windows-936" => match bt_platform::legacy_charsets::decode_gbk(bytes) {
            Some(text) => (text, false),
            None => (String::from_utf8_lossy(bytes).into_owned(), true),
        },
        "utf-8" | "utf8" | "us-ascii" | "ascii" | "" => match std::str::from_utf8(bytes) {
            Ok(text) => (text.to_owned(), false),
            Err(_) => (String::from_utf8_lossy(bytes).into_owned(), true),
        },
        _ => (
            String::from_utf8_lossy(bytes).into_owned(),
            !bytes.is_ascii(),
        ),
    }
}

/// **A header's value as text**: its encoded words (RFC 2047, `B` and `Q`) decoded, the
/// white space between two of them dropped, and raw 8-bit bytes read as UTF-8 — or, when
/// they are not UTF-8, as GBK, which is what such headers in Chinese mail are.
pub(crate) fn decode_header_value(value: &[u8]) -> String {
    let mut out = String::new();
    let mut plain: Vec<u8> = Vec::new();
    let mut after_word = false;
    let mut at = 0;
    while at < value.len() {
        if value[at..].starts_with(b"=?")
            && let Some((decoded, length)) = encoded_word(&value[at..])
        {
            let between_words = after_word && plain.iter().all(u8::is_ascii_whitespace);
            if !between_words {
                out.push_str(&raw_header_text(&plain));
            }
            plain.clear();
            out.push_str(&decoded);
            after_word = true;
            at += length;
            continue;
        }
        plain.push(value[at]);
        at += 1;
    }
    out.push_str(&raw_header_text(&plain));
    out.trim().to_owned()
}

/// Raw header bytes as text.
fn raw_header_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_owned(),
        Err(_) => bt_platform::legacy_charsets::decode_gbk(bytes)
            .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned()),
    }
}

/// **The longest an encoded word is** (RFC 2047 §2): its end is looked for within this many
/// bytes of its start, never further, so a header of unclosed `=?` costs a bounded look at
/// each and the whole decode stays linear in the header. A longer "word" is left as the
/// text it is.
const ENCODED_WORD_CEILING: usize = 75;

/// **One encoded word at the start of `text`** — `=?charset?B|Q?payload?=` — decoded, and
/// how many bytes it took; `None` when `text` does not start with one that ends within
/// [`ENCODED_WORD_CEILING`] bytes.
fn encoded_word(text: &[u8]) -> Option<(String, usize)> {
    let text = &text[..text.len().min(ENCODED_WORD_CEILING)];
    let rest = text.strip_prefix(b"=?")?;
    let charset_end = rest.iter().position(|byte| *byte == b'?')?;
    let charset = String::from_utf8_lossy(&rest[..charset_end]);
    // `charset*language`.
    let charset = charset.split('*').next().unwrap_or_default().to_owned();
    let rest = &rest[charset_end + 1..];
    let (&kind, rest) = rest.split_first()?;
    let rest = rest.strip_prefix(b"?")?;
    let payload_end = rest.windows(2).position(|pair| pair == b"?=")?;
    let payload = &rest[..payload_end];
    if payload.iter().any(|byte| byte.is_ascii_whitespace()) {
        return None;
    }
    let bytes = match kind.to_ascii_uppercase() {
        b'B' => base64_decoded(payload),
        b'Q' => {
            let spaced: Vec<u8> = payload
                .iter()
                .map(|byte| if *byte == b'_' { b' ' } else { *byte })
                .collect();
            quoted_printable_decoded(&spaced)
        }
        _ => return None,
    };
    let length = 2 + charset_end + 1 + 2 + payload_end + 2;
    Some((decode_charset(&bytes, &charset).0, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RED — **an encoded word ends within 75 bytes of its start** (RFC 2047 §2): a word of
    /// exactly 75 decodes, and one whose `?=` is the 76th byte's is left as its text.
    ///
    /// MUTATION (the review's P1, unbounded lookahead): look for the end in the whole rest of
    /// the header — the 76-byte word decodes and this goes red.
    #[test]
    fn an_encoded_word_ends_within_seventy_five_bytes() {
        let word = |payload: usize| format!("=?utf-8?Q?{}?=", "a".repeat(payload));
        assert_eq!(word(63).len(), ENCODED_WORD_CEILING);
        assert_eq!(decode_header_value(word(63).as_bytes()), "a".repeat(63));
        assert_eq!(decode_header_value(word(64).as_bytes()), word(64));
    }

    /// RED — **a header of unclosed encoded words is read in one pass**: 4 MiB of
    /// `=?utf-8?B?AAAA` with no `?=` anywhere is left as its own text. Each start is looked
    /// past for at most [`ENCODED_WORD_CEILING`] bytes, so this is linear in the header; the
    /// unbounded look it replaced took about 6 x 10^11 comparisons here (the suite's watchdog
    /// is what would stop that, as `check-timing-bound` keeps clocks out of tests).
    #[test]
    fn a_header_of_unclosed_encoded_words_is_read_in_one_pass() {
        let unit = "=?utf-8?B?AAAA";
        let header = unit.repeat(4 * 1024 * 1024 / unit.len());
        assert_eq!(decode_header_value(header.as_bytes()), header);
    }

    /// RED — **encoded words decode in every charset the model reads**, the white space
    /// between two of them dropped and the text around them kept.
    #[test]
    fn encoded_words_decode_in_each_charset() {
        assert_eq!(decode_header_value(b" =?UTF-8?B?5Lit5paH?="), "中文");
        assert_eq!(
            decode_header_value(b"=?iso-8859-1?Q?Caf=E9_cr=E8me?="),
            "Café crème"
        );
        assert_eq!(
            decode_header_value(b"=?UTF-8?Q?a?= =?UTF-8?Q?b?= and c"),
            "ab and c"
        );
        assert_eq!(decode_header_value(b"plain =?bogus"), "plain =?bogus");
        {
            assert_eq!(decode_header_value(b"=?GBK?B?1tDOxA==?="), "中文");
            assert_eq!(decode_header_value(b"=?gb2312?Q?=D6=D0=CE=C4?="), "中文");
            // Raw GBK bytes in a header, as some Chinese mail sends.
            assert_eq!(decode_header_value(b" \xD6\xD0\xCE\xC4"), "中文");
        }
    }

    /// RED — **a multipart message gives its plain text, its HTML, and its attachment by
    /// name**, each part's transfer encoding and charset undone, the attachment unopened.
    #[test]
    fn a_multipart_message_gives_text_html_and_named_attachments() {
        let message = b"From: =?UTF-8?B?5byg5LiJ?= <zhang@example.com>\r\n\
Subject: Report\r\n\
Message-ID: <1@example.com>\r\n\
MIME-Version: 1.0\r\n\
Content-Type: multipart/mixed; boundary=\"outer\"\r\n\
\r\n\
preamble\r\n\
--outer\r\n\
Content-Type: multipart/alternative; boundary=inner\r\n\
\r\n\
--inner\r\n\
Content-Type: text/plain; charset=iso-8859-1\r\n\
Content-Transfer-Encoding: quoted-printable\r\n\
\r\n\
Caf=E9 is =\r\n\
open.\r\n\
--inner\r\n\
Content-Type: text/html; charset=utf-8\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
PHA+5Lit5paHPC9wPg==\r\n\
--inner--\r\n\
--outer\r\n\
Content-Type: application/pdf\r\n\
Content-Disposition: attachment; filename*=UTF-8''%E6%8A%A5%E5%91%8A.pdf\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
JVBERi0xLjQK\r\n\
--outer--\r\n\
epilogue\r\n";
        let read = message_of(Some(7), message, false);
        assert_eq!(read.headers.from, "张三 <zhang@example.com>");
        assert_eq!(read.headers.subject, "Report");
        assert_eq!(read.headers.message_id, "<1@example.com>");
        let text = read.text.expect("the plain part");
        assert_eq!(text.text, "Café is open.");
        assert_eq!((text.charset.as_str(), text.lossy), ("iso-8859-1", false));
        assert_eq!(read.html.expect("the HTML part").text, "<p>中文</p>");
        assert_eq!(
            read.attachments,
            vec![AttachmentName {
                name: "报告.pdf".to_owned(),
                media_type: "application/pdf".to_owned(),
                encoded_bytes: 12,
            }]
        );
        assert!(!read.truncated);
    }

    /// RED — **a GBK part reads as its characters** (through the system), and a part in a
    /// charset the model has no reader for is read as UTF-8 and marked lossy.
    #[test]
    fn a_gbk_part_reads_and_an_unknown_charset_is_marked_lossy() {
        {
            let message = b"Content-Type: text/plain; charset=GBK\r\n\
Content-Transfer-Encoding: 8bit\r\n\
\r\n\
\xD6\xD0\xCE\xC4\r\n";
            let text = message_of(None, message, false).text.unwrap();
            assert_eq!((text.text.as_str(), text.lossy), ("中文\r\n", false));
        }
        let unknown = b"Content-Type: text/plain; charset=koi8-r\r\n\r\n\xF0\xD2\r\n";
        let text = message_of(None, unknown, false).text.unwrap();
        assert!(text.lossy, "{text:?}");
        assert_eq!(text.charset, "koi8-r");
    }

    /// RED — **a message cut inside a multipart says so**, and the parts before the cut are
    /// read.
    #[test]
    fn a_cut_multipart_is_marked_truncated() {
        let message = b"Content-Type: multipart/mixed; boundary=b\r\n\r\n\
--b\r\n\
Content-Type: text/plain\r\n\r\n\
first\r\n\
--b\r\n\
Content-Type: text/plain\r\n\r\n\
sec";
        let read = message_of(None, message, false);
        assert!(read.truncated);
        assert_eq!(read.text.unwrap().text, "first\n\nsec");
    }

    /// RED — **multiparts nested past the ceiling are left unread**, and the message says it
    /// was cut.
    #[test]
    fn multiparts_nested_past_the_ceiling_are_cut() {
        let mut message = Vec::new();
        for depth in 0..=DEPTH_CEILING + 1 {
            message.extend_from_slice(
                format!("Content-Type: multipart/mixed; boundary=b{depth}\r\n\r\n--b{depth}\r\n")
                    .as_bytes(),
            );
        }
        message.extend_from_slice(b"Content-Type: text/plain\r\n\r\ndeep\r\n");
        let read = message_of(None, &message, false);
        assert!(read.truncated);
        assert_eq!(read.text, None);
    }

    /// A search's summary: the decoded sender and subject, the first words of the text.
    #[test]
    fn a_summary_gives_sender_subject_and_snippet() {
        let message = b"From: a@example.com\r\nSubject: =?UTF-8?Q?Hello_there?=\r\n\
Date: Thu, 3 Dec 2026 10:00:00 +0000\r\n\r\nLine one.\r\n\r\n\t Line two.\r\n";
        let summary = summary_of(9, message, false);
        assert_eq!(summary.subject, "Hello there");
        assert_eq!(summary.snippet, "Line one. Line two.");
        assert_eq!(summary.date, "Thu, 3 Dec 2026 10:00:00 +0000");
        assert!(!summary.has_attachments);
    }
}
