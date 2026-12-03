//! **IMAP, read-only** (RFC 9051, and RFC 3501 servers): log in under TLS, list the
//! mailboxes, `EXAMINE` one, `UID SEARCH`, `UID FETCH` with `BODY.PEEK` and a byte range,
//! `LOGOUT`; and the one write, `APPEND` of a message just sent to a Sent mailbox.
//!
//! # Parsing a hostile server
//!
//! A response is read as lines and literals ([`read_response`]): a line ending in `{n}` is
//! followed by exactly `n` bytes, and `n` is checked against [`LITERAL_CEILING`] before one
//! of them is read; every line against its ceiling; a response's lines and literals
//! together against [`RESPONSE_CEILING`]. A status line (`OK`, `NO`, `BAD`, `BYE`,
//! `PREAUTH`, a continuation) carries no literal, whatever it ends with. The tokens
//! ([`tokens_of`]) are atoms, quoted strings (with only `\\` and `\"` escaped), literals,
//! `NIL` and parentheses; a list nested deeper than [`NESTING_CEILING`] is refused. An
//! answer is complete only at its tagged completion: an end of stream before it is
//! [`MailError::Cut`], however the TLS stream ended.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bt_platform::admission::WorkerCtx;
use bt_platform::tls::{TlsError, TlsPeer, TlsStream};

use super::model::{self, MailMessage, MailSummary};
use super::wire::{Redactor, SecuredWire, Wire};
use super::{
    LINE_CEILING, LITERAL_CEILING, MAILBOX_CEILING, MESSAGE_CEILING, MailCredentials, MailDay,
    MailError, MailQuery, MailRoad, MailSecurity, RESPONSE_CEILING, SEARCH_CEILING,
    SEARCH_LINE_CEILING, SUMMARY_PEEK,
};

/// **The deepest a parenthesised list may nest** in a response.
const NESTING_CEILING: usize = 16;

/// **One mailbox of the account.**
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mailbox {
    /// Its name as the server spells it, which is what a search or a read names.
    pub name: String,
    /// Its name as a person reads it (modified UTF-7 decoded).
    pub shown: String,
    /// The server's flags for it (`\Sent`, `\Noselect`, …).
    pub flags: Vec<String>,
}

impl Mailbox {
    /// Whether the server marks it as where sent mail goes (RFC 6154 `\Sent`).
    pub(crate) fn is_sent_mailbox(&self) -> bool {
        self.flags
            .iter()
            .any(|flag| flag.eq_ignore_ascii_case("\\Sent"))
    }
}

/// **A piece of one response**: a line's text, or the literal that followed it.
#[derive(Debug, PartialEq, Eq)]
enum Piece {
    Line(Vec<u8>),
    Literal(Vec<u8>),
}

/// **One token of a response.**
#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    /// An atom, a number or a flag.
    Atom(Vec<u8>),
    /// A quoted string or a literal.
    Text(Vec<u8>),
    /// `NIL`.
    Nil,
    /// `(`.
    Open,
    /// `)`.
    Close,
}

/// How a command ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Completion {
    Ok,
    No,
    Bad,
}

/// **A command's answer**: its untagged responses and its tagged completion.
struct Answer {
    untagged: Vec<Vec<Piece>>,
    completion: Completion,
    /// The completion's text, response code included.
    words: Vec<u8>,
}

/// **An argument of a command.**
enum Arg<'a> {
    /// Syntax this client writes: an atom, a sequence set, a parenthesised item list.
    Syntax(&'a str),
    /// A string the caller gave: sent quoted when it can be, as a literal when not.
    Text(&'a [u8]),
}

/// **A logged-in session.**
struct ImapSession<'w> {
    wire: SecuredWire<'w>,
    tag: u32,
}

/// The first word of a status line, upper-cased, and whether it is one.
fn status_word(line: &[u8]) -> Option<&'static str> {
    let mut words = line.split(|byte| *byte == b' ');
    let first = words.next()?;
    if first == b"+" {
        return Some("+");
    }
    let second = words.next()?;
    ["OK", "NO", "BAD", "BYE", "PREAUTH"]
        .into_iter()
        .find(|word| second.eq_ignore_ascii_case(word.as_bytes()))
}

/// **The length a line's trailing `{n}` (or `{n+}`) announces**, when it ends in one.
fn announced_literal(line: &[u8]) -> Option<u64> {
    let inner = line.strip_suffix(b"}")?;
    let open = inner.iter().rposition(|byte| *byte == b'{')?;
    let digits = &inner[open + 1..];
    let digits = digits.strip_suffix(b"+").unwrap_or(digits);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    // A number too long for `u64` is past every ceiling: announced as the largest there is.
    Some(
        std::str::from_utf8(digits)
            .ok()
            .and_then(|digits| digits.parse().ok())
            .unwrap_or(u64::MAX),
    )
}

/// **One response**: a line, and while it announces a literal, the literal and the line
/// after it. Charged to `budget`, the bytes the command's answer may still carry.
fn read_response(
    wire: &mut Wire<'_, '_>,
    step: &'static str,
    line_ceiling: usize,
    budget: &mut usize,
) -> Result<Vec<Piece>, MailError> {
    let mut pieces = Vec::new();
    loop {
        let line = wire.wire_line(step, line_ceiling)?;
        *budget = budget
            .checked_sub(line.len() + 2)
            .ok_or(MailError::ResponseTooLong)?;
        let literal = if pieces.is_empty() && status_word(&line).is_some() {
            None
        } else {
            announced_literal(&line)
        };
        pieces.push(Piece::Line(line));
        let Some(length) = literal else {
            return Ok(pieces);
        };
        if length > LITERAL_CEILING {
            return Err(MailError::LiteralTooLong { length });
        }
        let charged = usize::try_from(length).map_err(|_| MailError::LiteralTooLong { length })?;
        *budget = budget
            .checked_sub(charged)
            .ok_or(MailError::ResponseTooLong)?;
        pieces.push(Piece::Literal(wire.wire_exactly(step, length)?));
    }
}

/// **The tokens of a response.**
///
/// # Errors
///
/// What was wrong with it, for [`MailError::Garbled`].
fn tokens_of(pieces: &[Piece]) -> Result<Vec<Token>, &'static str> {
    let mut tokens = Vec::new();
    let mut index = 0;
    while index < pieces.len() {
        match &pieces[index] {
            Piece::Literal(_) => return Err("a literal no line announced"),
            Piece::Line(line) => {
                let followed = matches!(pieces.get(index + 1), Some(Piece::Literal(_)));
                let text = if followed {
                    let open = line
                        .iter()
                        .rposition(|byte| *byte == b'{')
                        .ok_or("a literal no line announced")?;
                    &line[..open]
                } else {
                    &line[..]
                };
                tokens_of_line(text, &mut tokens)?;
                if let (true, Some(Piece::Literal(literal))) = (followed, pieces.get(index + 1)) {
                    tokens.push(Token::Text(literal.clone()));
                    index += 1;
                }
            }
        }
        index += 1;
    }
    Ok(tokens)
}

/// The tokens of one line's text.
fn tokens_of_line(text: &[u8], tokens: &mut Vec<Token>) -> Result<(), &'static str> {
    let mut at = 0;
    while at < text.len() {
        match text[at] {
            b' ' => at += 1,
            b'(' => {
                tokens.push(Token::Open);
                at += 1;
            }
            b')' => {
                tokens.push(Token::Close);
                at += 1;
            }
            b'"' => {
                let mut value = Vec::new();
                at += 1;
                loop {
                    match text.get(at) {
                        None => return Err("a quoted string with no end"),
                        Some(b'"') => {
                            at += 1;
                            break;
                        }
                        Some(b'\\') => match text.get(at + 1) {
                            Some(escaped @ (b'\\' | b'"')) => {
                                value.push(*escaped);
                                at += 2;
                            }
                            _ => return Err("a quoted string with an escape IMAP has not"),
                        },
                        Some(byte) => {
                            value.push(*byte);
                            at += 1;
                        }
                    }
                }
                tokens.push(Token::Text(value));
            }
            _ => {
                let start = at;
                let mut brackets = 0usize;
                while at < text.len() {
                    match text[at] {
                        b'[' => brackets += 1,
                        b']' => brackets = brackets.saturating_sub(1),
                        b' ' | b'(' | b')' | b'"' if brackets == 0 => break,
                        byte if byte.is_ascii_control() => return Err("a control character"),
                        _ => {}
                    }
                    at += 1;
                }
                let atom = &text[start..at];
                tokens.push(if atom.eq_ignore_ascii_case(b"NIL") {
                    Token::Nil
                } else {
                    Token::Atom(atom.to_vec())
                });
            }
        }
    }
    Ok(())
}

/// **A string argument, as IMAP carries it**: quoted when every byte is printable ASCII,
/// as a literal when not. `None` asks for a literal.
fn quoted(value: &[u8]) -> Option<String> {
    if value.len() > 1000 || !value.iter().all(|byte| (0x20..0x7F).contains(byte)) {
        return None;
    }
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for byte in value {
        if matches!(byte, b'"' | b'\\') {
            out.push('\\');
        }
        out.push(char::from(*byte));
    }
    out.push('"');
    Some(out)
}

/// The completion of a tagged line, if `line` is `tag`'s.
fn completion_of(line: &[u8], tag: &str) -> Option<(Completion, Vec<u8>)> {
    let rest = line.strip_prefix(tag.as_bytes())?.strip_prefix(b" ")?;
    let (word, words) = match rest.iter().position(|byte| *byte == b' ') {
        Some(space) => (&rest[..space], &rest[space + 1..]),
        None => (rest, &rest[rest.len()..]),
    };
    let completion = if word.eq_ignore_ascii_case(b"OK") {
        Completion::Ok
    } else if word.eq_ignore_ascii_case(b"NO") {
        Completion::No
    } else if word.eq_ignore_ascii_case(b"BAD") {
        Completion::Bad
    } else {
        return None;
    };
    Some((completion, words.to_vec()))
}

/// The first line of a response.
fn first_line(pieces: &[Piece]) -> &[u8] {
    match pieces.first() {
        Some(Piece::Line(line)) => line,
        _ => &[],
    }
}

/// **Send `args` as the command tagged `tag`, and read its answer.**
fn imap_command(
    wire: &mut Wire<'_, '_>,
    tag: &str,
    step: &'static str,
    args: &[Arg<'_>],
    line_ceiling: usize,
    redactor: &Redactor,
) -> Result<Answer, MailError> {
    let mut budget = RESPONSE_CEILING;
    let mut untagged = Vec::new();
    let mut line = tag.as_bytes().to_vec();
    for arg in args {
        line.push(b' ');
        match arg {
            Arg::Syntax(syntax) => line.extend_from_slice(syntax.as_bytes()),
            Arg::Text(value) => match quoted(value) {
                Some(quoted) => line.extend_from_slice(quoted.as_bytes()),
                None => {
                    // A synchronising literal: the length, then the server's go-ahead, then
                    // the bytes.
                    line.extend_from_slice(format!("{{{}}}\r\n", value.len()).as_bytes());
                    wire.wire_send(&line)?;
                    line.clear();
                    loop {
                        let response = read_response(wire, step, line_ceiling, &mut budget)?;
                        let first = first_line(&response);
                        if first.starts_with(b"+") {
                            break;
                        }
                        if let Some((completion, words)) = completion_of(first, tag) {
                            return Ok(Answer {
                                untagged,
                                completion,
                                words,
                            });
                        }
                        refuse_goodbye(&response, step, redactor)?;
                        untagged.push(response);
                    }
                    wire.wire_send(value)?;
                }
            },
        }
    }
    line.extend_from_slice(b"\r\n");
    wire.wire_send(&line)?;
    loop {
        let response = read_response(wire, step, line_ceiling, &mut budget)?;
        if let Some((completion, words)) = completion_of(first_line(&response), tag) {
            return Ok(Answer {
                untagged,
                completion,
                words,
            });
        }
        refuse_goodbye(&response, step, redactor)?;
        untagged.push(response);
    }
}

/// An untagged `BYE` in the middle of a command: the server is going, with its words.
fn refuse_goodbye(
    response: &[Piece],
    step: &'static str,
    redactor: &Redactor,
) -> Result<(), MailError> {
    let line = first_line(response);
    if line.starts_with(b"* ") && status_word(line) == Some("BYE") {
        return Err(MailError::Refused {
            step,
            server_said: redactor.server_words(&line[2..]),
        });
    }
    Ok(())
}

/// **The answer, or its refusal**: a `NO` or `BAD` completion as [`MailError::Refused`].
fn require_ok(
    answer: Answer,
    step: &'static str,
    redactor: &Redactor,
) -> Result<Answer, MailError> {
    match answer.completion {
        Completion::Ok => Ok(answer),
        Completion::No | Completion::Bad => Err(MailError::Refused {
            step,
            server_said: redactor.server_words(&answer.words),
        }),
    }
}

/// **The capabilities a line's `[CAPABILITY …]` code names**, upper-cased.
fn capability_code(words: &[u8]) -> Option<Vec<String>> {
    let text = String::from_utf8_lossy(words);
    let open = text.find('[')?;
    let close = open + text[open..].find(']')?;
    let code = &text[open + 1..close];
    let mut parts = code.split_ascii_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("CAPABILITY") {
        return None;
    }
    Some(parts.map(str::to_ascii_uppercase).collect())
}

/// **The capabilities of the session now**: asked with `CAPABILITY`.
fn ask_capabilities(
    wire: &mut Wire<'_, '_>,
    tag: &str,
    redactor: &Redactor,
) -> Result<Vec<String>, MailError> {
    let step = "CAPABILITY";
    let answer = require_ok(
        imap_command(
            wire,
            tag,
            step,
            &[Arg::Syntax("CAPABILITY")],
            LINE_CEILING,
            redactor,
        )?,
        step,
        redactor,
    )?;
    let mut capabilities = Vec::new();
    for response in &answer.untagged {
        let tokens = tokens_of(response).map_err(|what| MailError::Garbled { step, what })?;
        if let [Token::Atom(star), Token::Atom(word), rest @ ..] = tokens.as_slice()
            && star == b"*"
            && word.eq_ignore_ascii_case(b"CAPABILITY")
        {
            for token in rest {
                if let Token::Atom(name) = token {
                    capabilities.push(String::from_utf8_lossy(name).to_ascii_uppercase());
                }
            }
        }
    }
    if capabilities.is_empty() {
        return Err(MailError::Garbled {
            step,
            what: "no capability was listed",
        });
    }
    Ok(capabilities)
}

/// **The greeting**: an untagged `OK`, and the capabilities it names, if it names them.
fn read_greeting(
    wire: &mut Wire<'_, '_>,
    redactor: &Redactor,
) -> Result<Option<Vec<String>>, MailError> {
    let step = "the greeting";
    let mut budget = LINE_CEILING;
    let greeting = read_response(wire, step, LINE_CEILING, &mut budget)?;
    let line = first_line(&greeting);
    if line.starts_with(b"* ") && status_word(line) == Some("OK") {
        return Ok(capability_code(line));
    }
    Err(MailError::Refused {
        step,
        server_said: redactor.server_words(line),
    })
}

/// **The plaintext dialogue of an upgrade**: the greeting, the capabilities, `STARTTLS`.
/// Nothing else is said in the clear: a server that offers no `STARTTLS` is refused here.
fn ask_for_tls(
    wire: &mut Wire<'_, '_>,
    credentials: &MailCredentials,
    redactor: &Redactor,
) -> Result<(), MailError> {
    let capabilities = match read_greeting(wire, redactor)? {
        Some(capabilities) => capabilities,
        None => ask_capabilities(wire, "s1", redactor)?,
    };
    if !capabilities.iter().any(|name| name == "STARTTLS") {
        return Err(MailError::NoTls {
            host: credentials.imap.host.clone(),
        });
    }
    let step = "STARTTLS";
    require_ok(
        imap_command(
            wire,
            "s2",
            step,
            &[Arg::Syntax("STARTTLS")],
            LINE_CEILING,
            redactor,
        )?,
        step,
        redactor,
    )?;
    Ok(())
}

/// The error a dialogue's failure is handed back through the socket as.
fn as_tls(error: &MailError) -> TlsError {
    match error {
        MailError::Tls(tls) => tls.clone(),
        other => TlsError::Refused {
            reason: other.to_string(),
        },
    }
}

/// **Log in on `wire`**, with what the server offers: `AUTHENTICATE PLAIN` where it lists
/// `AUTH=PLAIN`, `LOGIN` where it does not forbid it, and nothing otherwise. Called on the TLS
/// stream only, with the capabilities the server listed under TLS.
fn log_in_on(
    wire: &mut Wire<'_, '_>,
    tag: &str,
    capabilities: &[String],
    credentials: &MailCredentials,
    redactor: &Redactor,
) -> Result<(), MailError> {
    let step = "the login";
    let has = |name: &str| capabilities.iter().any(|listed| listed == name);
    let login = credentials.login.as_bytes();
    let password = credentials.password.reveal_for_login().as_bytes();
    let answer = if has("AUTH=PLAIN") {
        let mut plain = Vec::with_capacity(login.len() + password.len() + 2);
        plain.push(0);
        plain.extend_from_slice(login);
        plain.push(0);
        plain.extend_from_slice(password);
        let encoded = BASE64.encode(&plain);
        if has("SASL-IR") {
            imap_command(
                wire,
                tag,
                step,
                &[Arg::Syntax("AUTHENTICATE PLAIN"), Arg::Syntax(&encoded)],
                LINE_CEILING,
                redactor,
            )?
        } else {
            authenticate_after_go_ahead(wire, tag, &encoded, redactor)?
        }
    } else if !has("LOGINDISABLED") {
        imap_command(
            wire,
            tag,
            step,
            &[Arg::Syntax("LOGIN"), Arg::Text(login), Arg::Text(password)],
            LINE_CEILING,
            redactor,
        )?
    } else {
        return Err(MailError::NoLoginOffered);
    };
    match answer.completion {
        Completion::Ok => Ok(()),
        Completion::No => {
            let words = String::from_utf8_lossy(&answer.words).to_ascii_uppercase();
            let other_code = words.starts_with('[')
                && !words.starts_with("[AUTHENTICATIONFAILED")
                && !words.starts_with("[AUTHORIZATIONFAILED");
            let server_said = redactor.server_words(&answer.words);
            if other_code {
                Err(MailError::Refused { step, server_said })
            } else {
                Err(MailError::PasswordRefused { server_said })
            }
        }
        Completion::Bad => Err(MailError::Refused {
            step,
            server_said: redactor.server_words(&answer.words),
        }),
    }
}

/// `AUTHENTICATE PLAIN`, its response sent after the server's go-ahead.
fn authenticate_after_go_ahead(
    wire: &mut Wire<'_, '_>,
    tag: &str,
    encoded: &str,
    redactor: &Redactor,
) -> Result<Answer, MailError> {
    let step = "the login";
    wire.wire_send(format!("{tag} AUTHENTICATE PLAIN\r\n").as_bytes())?;
    let mut budget = RESPONSE_CEILING;
    let mut untagged = Vec::new();
    loop {
        let response = read_response(wire, step, LINE_CEILING, &mut budget)?;
        let first = first_line(&response);
        if let Some((completion, words)) = completion_of(first, tag) {
            return Ok(Answer {
                untagged,
                completion,
                words,
            });
        }
        if first.starts_with(b"+") {
            break;
        }
        refuse_goodbye(&response, step, redactor)?;
        untagged.push(response);
    }
    wire.wire_send(format!("{encoded}\r\n").as_bytes())?;
    loop {
        let response = read_response(wire, step, LINE_CEILING, &mut budget)?;
        if let Some((completion, words)) = completion_of(first_line(&response), tag) {
            return Ok(Answer {
                untagged,
                completion,
                words,
            });
        }
        refuse_goodbye(&response, step, redactor)?;
        untagged.push(response);
    }
}

impl<'w> ImapSession<'w> {
    /// The next tag.
    fn next_imap_tag(&mut self) -> String {
        self.tag += 1;
        format!("a{}", self.tag)
    }

    /// **A command of the session.**
    fn session_command(
        &mut self,
        step: &'static str,
        args: &[Arg<'_>],
        line_ceiling: usize,
        redactor: &Redactor,
    ) -> Result<Answer, MailError> {
        let tag = self.next_imap_tag();
        imap_command(
            &mut Wire::Secured(&mut self.wire),
            &tag,
            step,
            args,
            line_ceiling,
            redactor,
        )
    }

    /// **Log in** under TLS, with the capabilities the server listed under TLS.
    fn log_in(
        &mut self,
        capabilities: &[String],
        credentials: &MailCredentials,
        redactor: &Redactor,
    ) -> Result<(), MailError> {
        let tag = self.next_imap_tag();
        log_in_on(
            &mut Wire::Secured(&mut self.wire),
            &tag,
            capabilities,
            credentials,
            redactor,
        )
    }

    /// **Open `mailbox` read-only** (`EXAMINE`).
    fn examine(&mut self, mailbox: &str, redactor: &Redactor) -> Result<(), MailError> {
        let step = "opening the mailbox";
        let answer = self.session_command(
            step,
            &[Arg::Syntax("EXAMINE"), Arg::Text(mailbox.as_bytes())],
            LINE_CEILING,
            redactor,
        )?;
        require_ok(answer, step, redactor).map(drop)
    }

    /// **`UID FETCH` of `uids`**, `peek` bytes of each from its start: each UID's size and
    /// bytes.
    fn fetch_uids(
        &mut self,
        uids: &[u32],
        peek: u32,
        redactor: &Redactor,
    ) -> Result<Vec<Fetched>, MailError> {
        let step = "fetching";
        let set = uids
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        let items = format!("(UID RFC822.SIZE BODY.PEEK[]<0.{peek}>)");
        let answer = require_ok(
            self.session_command(
                step,
                &[
                    Arg::Syntax("UID FETCH"),
                    Arg::Syntax(&set),
                    Arg::Syntax(&items),
                ],
                LINE_CEILING,
                redactor,
            )?,
            step,
            redactor,
        )?;
        let mut fetched = Vec::new();
        for response in &answer.untagged {
            let tokens = tokens_of(response).map_err(|what| MailError::Garbled { step, what })?;
            if let Some(one) =
                fetched_of(&tokens).map_err(|what| MailError::Garbled { step, what })?
            {
                fetched.push(one);
            }
        }
        Ok(fetched)
    }

    /// **`LOGOUT`, and the end of the stream.** The errand's answer is already whole, so a
    /// server that leaves badly changes nothing.
    fn log_out(mut self, redactor: &Redactor) {
        let _ = self.session_command("LOGOUT", &[Arg::Syntax("LOGOUT")], LINE_CEILING, redactor);
        self.wire.close_secured();
    }
}

/// **One message a `FETCH` answered.**
#[derive(Debug, PartialEq, Eq)]
struct Fetched {
    uid: u32,
    size: Option<u64>,
    bytes: Vec<u8>,
}

/// A number token.
fn number_of(token: &Token) -> Option<u64> {
    match token {
        Token::Atom(digits) if !digits.is_empty() && digits.iter().all(u8::is_ascii_digit) => {
            std::str::from_utf8(digits).ok()?.parse().ok()
        }
        _ => None,
    }
}

/// **A `* n FETCH (…)` response's UID, size and body**; `None` for any other response, and
/// for a `FETCH` with no UID (a server's news about flags).
fn fetched_of(tokens: &[Token]) -> Result<Option<Fetched>, &'static str> {
    let [
        Token::Atom(star),
        number,
        Token::Atom(word),
        Token::Open,
        items @ ..,
    ] = tokens
    else {
        return Ok(None);
    };
    if star != b"*" || number_of(number).is_none() || !word.eq_ignore_ascii_case(b"FETCH") {
        return Ok(None);
    }
    let (mut uid, mut size, mut bytes) = (None, None, None);
    let mut at = 0;
    loop {
        match items.get(at) {
            None => return Err("a FETCH with no end"),
            Some(Token::Close) => break,
            Some(Token::Atom(name)) => {
                let value_at = at + 1;
                let after = skip_value(items, value_at)?;
                let value = items.get(value_at);
                if name.eq_ignore_ascii_case(b"UID") {
                    uid = value.and_then(number_of);
                } else if name.eq_ignore_ascii_case(b"RFC822.SIZE") {
                    size = value.and_then(number_of);
                } else if name.len() >= 5 && name[..5].eq_ignore_ascii_case(b"BODY[") {
                    bytes = match value {
                        Some(Token::Text(text)) => Some(text.clone()),
                        Some(Token::Nil) => Some(Vec::new()),
                        _ => return Err("a body that is not a string"),
                    };
                }
                at = after;
            }
            Some(_) => return Err("a FETCH item with no name"),
        }
    }
    let Some(uid) = uid else {
        return Ok(None);
    };
    let uid = u32::try_from(uid).map_err(|_| "a UID past 32 bits")?;
    Ok(Some(Fetched {
        uid,
        size,
        bytes: bytes.unwrap_or_default(),
    }))
}

/// **Where the value at `at` ends**: past one token, or past a parenthesised list, nested
/// at most [`NESTING_CEILING`] deep.
fn skip_value(tokens: &[Token], at: usize) -> Result<usize, &'static str> {
    match tokens.get(at) {
        None => Err("a FETCH item with no value"),
        Some(Token::Open) => {
            let mut depth = 0usize;
            let mut index = at;
            loop {
                match tokens.get(index) {
                    None => return Err("a list with no end"),
                    Some(Token::Open) => {
                        depth += 1;
                        if depth > NESTING_CEILING {
                            return Err("a list nested too deep");
                        }
                    }
                    Some(Token::Close) => {
                        depth -= 1;
                        if depth == 0 {
                            return Ok(index + 1);
                        }
                    }
                    Some(_) => {}
                }
                index += 1;
            }
        }
        Some(Token::Close) => Err("a FETCH item with no value"),
        Some(_) => Ok(at + 1),
    }
}

/// **A session opened and logged in**, by the account's road.
fn open_session<'w>(
    worker: &'w WorkerCtx,
    road: &MailRoad,
    credentials: &MailCredentials,
    redactor: &Redactor,
) -> Result<ImapSession<'w>, MailError> {
    let server = &credentials.imap;
    let peer = TlsPeer {
        host: &server.host,
        port: server.port,
    };
    let mut session = match server.security {
        MailSecurity::Implicit => {
            let stream = TlsStream::connect(worker, peer, &road.trust, road.timeouts)
                .map_err(MailError::Tls)?;
            let mut session = ImapSession {
                wire: SecuredWire::over_stream(stream),
                tag: 0,
            };
            let named = read_greeting(&mut Wire::Secured(&mut session.wire), redactor)?;
            let capabilities = match named {
                Some(capabilities) => capabilities,
                None => {
                    let tag = session.next_imap_tag();
                    ask_capabilities(&mut Wire::Secured(&mut session.wire), &tag, redactor)?
                }
            };
            session.log_in(&capabilities, credentials, redactor)?;
            return Ok(session);
        }
        MailSecurity::StartTls => {
            let mut failure = None;
            let upgraded =
                TlsStream::connect_upgrading(worker, peer, &road.trust, road.timeouts, |plain| {
                    ask_for_tls(&mut Wire::Clear(plain), credentials, redactor).map_err(|error| {
                        let tls = as_tls(&error);
                        failure = Some(error);
                        tls
                    })
                });
            match upgraded {
                Ok(stream) => ImapSession {
                    wire: SecuredWire::over_stream(stream),
                    tag: 0,
                },
                Err(tls) => return Err(failure.unwrap_or(MailError::Tls(tls))),
            }
        }
    };
    // What the server said before TLS is thrown away: the login is chosen from what it says
    // now (RFC 9051 §6.2.1).
    let tag = session.next_imap_tag();
    let capabilities = ask_capabilities(&mut Wire::Secured(&mut session.wire), &tag, redactor)?;
    session.log_in(&capabilities, credentials, redactor)?;
    Ok(session)
}

/// **The account's mailboxes** (`LIST "" "*"`), at most [`MAILBOX_CEILING`].
pub(crate) fn list_mailboxes(
    worker: &WorkerCtx,
    road: &MailRoad,
    credentials: &MailCredentials,
    redactor: &Redactor,
) -> Result<Vec<Mailbox>, MailError> {
    let mut session = open_session(worker, road, credentials, redactor)?;
    let step = "listing the mailboxes";
    let answer = require_ok(
        session.session_command(
            step,
            &[Arg::Syntax("LIST"), Arg::Text(b""), Arg::Text(b"*")],
            LINE_CEILING,
            redactor,
        )?,
        step,
        redactor,
    )?;
    let mut mailboxes = Vec::new();
    for response in &answer.untagged {
        let tokens = tokens_of(response).map_err(|what| MailError::Garbled { step, what })?;
        if let Some(mailbox) =
            mailbox_of(&tokens).map_err(|what| MailError::Garbled { step, what })?
            && mailboxes.len() < MAILBOX_CEILING
        {
            mailboxes.push(mailbox);
        }
    }
    session.log_out(redactor);
    Ok(mailboxes)
}

/// **A `* LIST (flags) delimiter name` response's mailbox**; `None` for any other.
fn mailbox_of(tokens: &[Token]) -> Result<Option<Mailbox>, &'static str> {
    let [Token::Atom(star), Token::Atom(word), Token::Open, rest @ ..] = tokens else {
        return Ok(None);
    };
    if star != b"*" || !word.eq_ignore_ascii_case(b"LIST") {
        return Ok(None);
    }
    let close = rest
        .iter()
        .position(|token| *token == Token::Close)
        .ok_or("a LIST with no end to its flags")?;
    let flags = rest[..close]
        .iter()
        .map(|token| match token {
            Token::Atom(flag) => Ok(String::from_utf8_lossy(flag).into_owned()),
            _ => Err("a LIST flag that is not an atom"),
        })
        .collect::<Result<Vec<_>, _>>()?;
    let name = match rest.get(close + 2) {
        Some(Token::Atom(name) | Token::Text(name)) => String::from_utf8_lossy(name).into_owned(),
        _ => return Err("a LIST with no name"),
    };
    let shown = shown_mailbox_name(&name);
    Ok(Some(Mailbox { name, shown, flags }))
}

/// **A mailbox name as a person reads it**: modified UTF-7 (RFC 3501 §5.1.3) decoded, or
/// the name as it stands when it is not that.
fn shown_mailbox_name(name: &str) -> String {
    let mut out = String::new();
    let mut rest = name;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(dash) = after.find('-') else {
            return name.to_owned();
        };
        let encoded = &after[..dash];
        if encoded.is_empty() {
            out.push('&');
        } else {
            let standard: String = encoded
                .chars()
                .map(|character| if character == ',' { '/' } else { character })
                .collect();
            let engine = base64::engine::GeneralPurpose::new(
                &base64::alphabet::STANDARD,
                base64::engine::GeneralPurposeConfig::new()
                    .with_decode_padding_mode(base64::engine::DecodePaddingMode::RequireNone)
                    .with_decode_allow_trailing_bits(true),
            );
            let Ok(bytes) = engine.decode(standard.as_bytes()) else {
                return name.to_owned();
            };
            if bytes.len() % 2 != 0 {
                return name.to_owned();
            }
            let units: Vec<u16> = bytes
                .chunks_exact(2)
                .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
                .collect();
            let Ok(decoded) = String::from_utf16(&units) else {
                return name.to_owned();
            };
            out.push_str(&decoded);
        }
        rest = &after[dash + 1..];
    }
    out.push_str(rest);
    out
}

/// IMAP's spelling of a search date: `3-Dec-2026`.
fn search_date(day: MailDay) -> Option<String> {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = MONTHS.get(usize::from(day.month).checked_sub(1)?)?;
    (1..=31)
        .contains(&day.day)
        .then(|| format!("{}-{month}-{}", day.day, day.year))
}

/// **The newest messages of `mailbox` that match `query`**, at most `limit` and at most
/// [`SEARCH_CEILING`], each fetched up to [`SUMMARY_PEEK`] bytes for its summary.
pub(crate) fn search_mailbox(
    worker: &WorkerCtx,
    road: &MailRoad,
    credentials: &MailCredentials,
    redactor: &Redactor,
    mailbox: &str,
    query: &MailQuery,
    limit: usize,
) -> Result<Vec<MailSummary>, MailError> {
    let step = "searching";
    let dates = [
        ("SINCE", query.since.map(search_date)),
        ("BEFORE", query.before.map(search_date)),
    ];
    for (_, date) in &dates {
        if matches!(date, Some(None)) {
            return Err(MailError::Garbled {
                step,
                what: "a date that is not a calendar day",
            });
        }
    }
    let mut session = open_session(worker, road, credentials, redactor)?;
    session.examine(mailbox, redactor)?;
    let words = [
        ("FROM", &query.from),
        ("TO", &query.to),
        ("SUBJECT", &query.subject),
        ("TEXT", &query.text),
    ];
    let mut args = vec![Arg::Syntax("UID SEARCH")];
    if words
        .iter()
        .any(|(_, value)| value.as_deref().is_some_and(|value| !value.is_ascii()))
    {
        args.push(Arg::Syntax("CHARSET UTF-8"));
    }
    let mut conditions = 0;
    for (key, value) in &words {
        if let Some(value) = value {
            args.push(Arg::Syntax(key));
            args.push(Arg::Text(value.as_bytes()));
            conditions += 1;
        }
    }
    let spelled: Vec<(&str, String)> = dates
        .into_iter()
        .filter_map(|(key, date)| date.flatten().map(|date| (key, date)))
        .collect();
    for (key, date) in &spelled {
        args.push(Arg::Syntax(key));
        args.push(Arg::Syntax(date));
        conditions += 1;
    }
    if query.unseen {
        args.push(Arg::Syntax("UNSEEN"));
        conditions += 1;
    }
    if conditions == 0 {
        args.push(Arg::Syntax("ALL"));
    }
    let answer = require_ok(
        session.session_command(step, &args, SEARCH_LINE_CEILING, redactor)?,
        step,
        redactor,
    )?;
    let mut uids = Vec::new();
    for response in &answer.untagged {
        let tokens = tokens_of(response).map_err(|what| MailError::Garbled { step, what })?;
        if let [Token::Atom(star), Token::Atom(word), numbers @ ..] = tokens.as_slice()
            && star == b"*"
            && word.eq_ignore_ascii_case(b"SEARCH")
        {
            for number in numbers {
                let uid = number_of(number)
                    .and_then(|uid| u32::try_from(uid).ok())
                    .ok_or(MailError::Garbled {
                        step,
                        what: "a SEARCH result that is not a UID",
                    })?;
                uids.push(uid);
            }
        }
    }
    uids.sort_unstable_by(|a, b| b.cmp(a));
    uids.dedup();
    uids.truncate(limit.min(SEARCH_CEILING));
    if uids.is_empty() {
        session.log_out(redactor);
        return Ok(Vec::new());
    }
    let fetched = session.fetch_uids(&uids, SUMMARY_PEEK, redactor)?;
    session.log_out(redactor);
    Ok(uids
        .iter()
        .filter_map(|uid| fetched.iter().find(|one| one.uid == *uid))
        .map(|one| {
            let cut = one.size.is_some_and(|size| size > one.bytes.len() as u64);
            model::summary_of(one.uid, &one.bytes, cut)
        })
        .collect())
}

/// **One message of `mailbox`**, up to [`MESSAGE_CEILING`] bytes of it.
pub(crate) fn read_message(
    worker: &WorkerCtx,
    road: &MailRoad,
    credentials: &MailCredentials,
    redactor: &Redactor,
    mailbox: &str,
    uid: u32,
) -> Result<MailMessage, MailError> {
    let mut session = open_session(worker, road, credentials, redactor)?;
    session.examine(mailbox, redactor)?;
    let fetched = session.fetch_uids(&[uid], MESSAGE_CEILING, redactor)?;
    session.log_out(redactor);
    let one = fetched
        .into_iter()
        .find(|one| one.uid == uid)
        .ok_or(MailError::NoSuchMessage { uid })?;
    let cut = one.size.is_some_and(|size| size > one.bytes.len() as u64);
    Ok(model::message_of(Some(uid), &one.bytes, cut))
}

/// **Append `message` to `mailbox`**, marked read: the Sent copy of a message the SMTP
/// server accepted.
pub(crate) fn file_sent_copy(
    worker: &WorkerCtx,
    road: &MailRoad,
    credentials: &MailCredentials,
    redactor: &Redactor,
    mailbox: &str,
    message: &[u8],
) -> Result<(), MailError> {
    let mut session = open_session(worker, road, credentials, redactor)?;
    let step = "filing the Sent copy";
    let answer = session.session_command(
        step,
        &[
            Arg::Syntax("APPEND"),
            Arg::Text(mailbox.as_bytes()),
            Arg::Syntax("(\\Seen)"),
            // Always a literal: a message has line breaks.
            Arg::Text(message),
        ],
        LINE_CEILING,
        redactor,
    )?;
    require_ok(answer, step, redactor)?;
    session.log_out(redactor);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> Piece {
        Piece::Line(text.as_bytes().to_vec())
    }

    /// RED — **a FETCH answer's UID, size and literal body are read**, and a flags-only
    /// FETCH (no UID) is no message.
    #[test]
    fn a_fetch_response_gives_its_uid_size_and_body() {
        let pieces = vec![
            line("* 3 FETCH (UID 41 RFC822.SIZE 9 FLAGS (\\Seen (x)) BODY[]<0> {5}"),
            Piece::Literal(b"hello".to_vec()),
            line(")"),
        ];
        let tokens = tokens_of(&pieces).unwrap();
        assert_eq!(
            fetched_of(&tokens).unwrap(),
            Some(Fetched {
                uid: 41,
                size: Some(9),
                bytes: b"hello".to_vec()
            })
        );
        let news = tokens_of(&[line("* 3 FETCH (FLAGS (\\Seen))")]).unwrap();
        assert_eq!(fetched_of(&news).unwrap(), None);
    }

    /// RED — **a list nested past the ceiling is refused**, not walked.
    #[test]
    fn a_fetch_nested_past_the_ceiling_is_refused() {
        let deep = format!(
            "* 1 FETCH (UID 1 X {}{})",
            "(".repeat(NESTING_CEILING + 1),
            ")".repeat(NESTING_CEILING + 1)
        );
        let tokens = tokens_of(&[line(&deep)]).unwrap();
        assert_eq!(fetched_of(&tokens), Err("a list nested too deep"));
    }

    /// RED — **quoted strings unescape only what IMAP escapes**, and refuse anything else.
    #[test]
    fn quoted_strings_unescape_only_backslash_and_quote() {
        let tokens = tokens_of(&[line(r#"* LIST () "/" "a\"b\\c""#)]).unwrap();
        assert_eq!(tokens.last(), Some(&Token::Text(br#"a"b\c"#.to_vec())));
        assert!(tokens_of(&[line(r#"* LIST () "/" "a\nb""#)]).is_err());
        assert!(tokens_of(&[line(r#"* LIST () "/" "open"#)]).is_err());
    }

    /// RED — **a literal is announced only at a line's end, and never by a status line**.
    #[test]
    fn a_literal_is_announced_by_a_data_line_only() {
        assert_eq!(announced_literal(b"* 1 FETCH (BODY[] {12}"), Some(12));
        assert_eq!(announced_literal(b"* 1 FETCH (BODY[] {12+}"), Some(12));
        assert_eq!(
            announced_literal(b"* 1 FETCH (BODY[] {99999999999999999999999}"),
            Some(u64::MAX)
        );
        assert_eq!(announced_literal(b"* 1 FETCH (BODY[] {1a}"), None);
        assert_eq!(status_word(b"a1 OK done {5}"), Some("OK"));
        assert_eq!(status_word(b"* BYE going {5}"), Some("BYE"));
        assert_eq!(status_word(b"* 1 FETCH (UID 1)"), None);
    }

    /// RED — **a string is quoted when it can be and a literal when it cannot.**
    #[test]
    fn a_string_is_quoted_or_left_to_a_literal() {
        assert_eq!(quoted(br#"a"b"#).as_deref(), Some(r#""a\"b""#));
        assert_eq!(quoted(b"line\r\nbreak"), None);
        assert_eq!(quoted("中文".as_bytes()), None);
    }

    /// RED — **modified UTF-7 names read as a person writes them** (`&-` is `&`), and a
    /// name that is not modified UTF-7 stands as it is.
    #[test]
    fn mailbox_names_decode_modified_utf7() {
        assert_eq!(shown_mailbox_name("&XfJT0ZAB-"), "已发送");
        assert_eq!(shown_mailbox_name("INBOX/A&-B"), "INBOX/A&B");
        assert_eq!(shown_mailbox_name("Broken&abc"), "Broken&abc");
        assert_eq!(shown_mailbox_name("[Gmail]/Sent Mail"), "[Gmail]/Sent Mail");
    }

    /// RED — **a LIST line gives its flags and its name**, quoted or literal.
    #[test]
    fn a_list_line_gives_flags_and_name() {
        let tokens = tokens_of(&[line(
            r#"* LIST (\HasNoChildren \Sent) "/" "[Gmail]/Sent Mail""#,
        )])
        .unwrap();
        let mailbox = mailbox_of(&tokens).unwrap().unwrap();
        assert_eq!(mailbox.name, "[Gmail]/Sent Mail");
        assert!(mailbox.is_sent_mailbox());
        let tokens = tokens_of(&[line("* LIST () NIL INBOX")]).unwrap();
        assert_eq!(mailbox_of(&tokens).unwrap().unwrap().name, "INBOX");
    }

    /// The search dates IMAP spells, and a day that is none refused.
    #[test]
    fn search_dates_are_imaps() {
        assert_eq!(
            search_date(MailDay {
                year: 2026,
                month: 12,
                day: 3
            })
            .as_deref(),
            Some("3-Dec-2026")
        );
        assert_eq!(
            search_date(MailDay {
                year: 2026,
                month: 13,
                day: 3
            }),
            None
        );
    }
}
