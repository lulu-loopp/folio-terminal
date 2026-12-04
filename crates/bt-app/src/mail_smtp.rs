//! **SMTP, one frozen message per session** (RFC 5321, RFC 3207 `STARTTLS`, RFC 4954
//! `AUTH`): the greeting, `EHLO`, `STARTTLS` on the upgrade road, `AUTH PLAIN` or
//! `AUTH LOGIN`, `MAIL FROM`, one `RCPT TO` per recipient, `DATA` with the record's message
//! dot-stuffed, and `QUIT`, whose `221` ends the session.
//!
//! The send begins with the record's check ([`check_record`]): the account and its
//! generation the record was frozen for must be the account the send is made with, and its
//! sender the account's login. A difference refuses the send before a byte reaches the
//! server. Nothing but [`SendRecord::message_bytes`] is ever written after `DATA`.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use bt_platform::admission::WorkerCtx;
use bt_platform::tls::{TlsError, TlsPeer, TlsStream};

use super::wire::{Redactor, SecuredWire, Wire};
use super::writer::SendRecord;
use super::{LINE_CEILING, MailCredentials, MailError, MailRoad, MailSecurity, ServerWords};

/// **The most lines one reply may have** (an `EHLO` lists its extensions one to a line).
const REPLY_LINES_CEILING: usize = 200;

/// **The name this client gives in `EHLO`**: an address literal, which names no machine
/// and no person (RFC 5321 §4.1.4 allows it where the client has no name to give).
const EHLO_NAME: &str = "[127.0.0.1]";

/// **One reply**: its code and the text of each of its lines.
struct Reply {
    code: u16,
    lines: Vec<Vec<u8>>,
}

impl Reply {
    /// The reply's words, its code first and its lines joined, as [`ServerWords`].
    fn reply_words(&self, redactor: &Redactor) -> ServerWords {
        let mut joined = format!("{} ", self.code).into_bytes();
        joined.extend_from_slice(&self.lines.join(&b' '));
        redactor.server_words(&joined)
    }
}

/// **One reply, read whole**: lines `ddd-text` until a line `ddd text` (or `ddd`), every line
/// with the same code.
fn read_reply(wire: &mut Wire<'_, '_>, step: &'static str) -> Result<Reply, MailError> {
    let mut code = None;
    let mut lines = Vec::new();
    loop {
        if lines.len() == REPLY_LINES_CEILING {
            return Err(MailError::ResponseTooLong);
        }
        let line = wire.wire_line(step, LINE_CEILING)?;
        let garbled = MailError::Garbled {
            step,
            what: "a reply line without a three-digit code",
        };
        let digits = line.get(..3).ok_or(garbled.clone())?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return Err(garbled);
        }
        let this: u16 = std::str::from_utf8(digits)
            .ok()
            .and_then(|digits| digits.parse().ok())
            .ok_or(garbled.clone())?;
        if *code.get_or_insert(this) != this {
            return Err(MailError::Garbled {
                step,
                what: "a reply whose lines carry different codes",
            });
        }
        let last = match line.get(3) {
            None | Some(b' ') => true,
            Some(b'-') => false,
            Some(_) => return Err(garbled),
        };
        lines.push(line.get(4..).unwrap_or_default().to_vec());
        if last {
            return Ok(Reply { code: this, lines });
        }
    }
}

/// **Send `command` and read its reply.**
fn smtp_command(
    wire: &mut Wire<'_, '_>,
    step: &'static str,
    command: &[u8],
) -> Result<Reply, MailError> {
    wire.wire_send(command)?;
    read_reply(wire, step)
}

/// The reply, or a refusal of `step` in its words.
fn expect_code(
    reply: Reply,
    wanted: u16,
    step: &'static str,
    redactor: &Redactor,
) -> Result<Reply, MailError> {
    if reply.code == wanted {
        Ok(reply)
    } else {
        Err(MailError::Refused {
            step,
            server_said: reply.reply_words(redactor),
        })
    }
}

/// **`EHLO`, and the extensions it lists**, upper-cased (`STARTTLS`, `AUTH PLAIN LOGIN`).
fn say_hello(wire: &mut Wire<'_, '_>, redactor: &Redactor) -> Result<Vec<String>, MailError> {
    let step = "EHLO";
    let reply = expect_code(
        smtp_command(wire, step, format!("EHLO {EHLO_NAME}\r\n").as_bytes())?,
        250,
        step,
        redactor,
    )?;
    Ok(reply
        .lines
        .iter()
        .skip(1)
        .map(|line| String::from_utf8_lossy(line).trim().to_ascii_uppercase())
        .collect())
}

/// The greeting: `220`.
fn read_smtp_greeting(wire: &mut Wire<'_, '_>, redactor: &Redactor) -> Result<(), MailError> {
    let step = "the greeting";
    expect_code(read_reply(wire, step)?, 220, step, redactor).map(drop)
}

/// **The plaintext dialogue of an upgrade**: the greeting, `EHLO`, `STARTTLS`. A server
/// whose `EHLO` lists no `STARTTLS` is refused here, before anything else is said.
fn ask_for_smtp_tls(
    wire: &mut Wire<'_, '_>,
    credentials: &MailCredentials,
    redactor: &Redactor,
) -> Result<(), MailError> {
    read_smtp_greeting(wire, redactor)?;
    let extensions = say_hello(wire, redactor)?;
    if !extensions.iter().any(|extension| extension == "STARTTLS") {
        return Err(MailError::NoTls {
            host: credentials.smtp.host.clone(),
        });
    }
    let step = "STARTTLS";
    expect_code(
        smtp_command(wire, step, b"STARTTLS\r\n")?,
        220,
        step,
        redactor,
    )
    .map(drop)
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

/// **Log in on `wire`**, with what `EHLO` listed under TLS: `AUTH PLAIN` where it is
/// listed, `AUTH LOGIN` where only that is, and nothing otherwise — an SMTP server that
/// takes mail without a login is not one this client sends through.
fn smtp_authenticate(
    wire: &mut Wire<'_, '_>,
    extensions: &[String],
    credentials: &MailCredentials,
    redactor: &Redactor,
) -> Result<(), MailError> {
    let step = "the login";
    let mechanisms: Vec<&str> = extensions
        .iter()
        .filter_map(|extension| {
            extension
                .strip_prefix("AUTH ")
                .or_else(|| extension.strip_prefix("AUTH="))
        })
        .flat_map(str::split_ascii_whitespace)
        .collect();
    let login = credentials.login.as_bytes();
    let password = credentials.password.reveal_for_login().as_bytes();
    let reply = if mechanisms.contains(&"PLAIN") {
        let mut plain = Vec::with_capacity(login.len() + password.len() + 2);
        plain.push(0);
        plain.extend_from_slice(login);
        plain.push(0);
        plain.extend_from_slice(password);
        smtp_command(
            wire,
            step,
            format!("AUTH PLAIN {}\r\n", BASE64.encode(&plain)).as_bytes(),
        )?
    } else if mechanisms.contains(&"LOGIN") {
        expect_code(
            smtp_command(wire, step, b"AUTH LOGIN\r\n")?,
            334,
            step,
            redactor,
        )?;
        expect_code(
            smtp_command(
                wire,
                step,
                format!("{}\r\n", BASE64.encode(login)).as_bytes(),
            )?,
            334,
            step,
            redactor,
        )?;
        smtp_command(
            wire,
            step,
            format!("{}\r\n", BASE64.encode(password)).as_bytes(),
        )?
    } else {
        return Err(MailError::NoLoginOffered);
    };
    match reply.code {
        235 => Ok(()),
        535 => Err(MailError::PasswordRefused {
            server_said: reply.reply_words(redactor),
        }),
        _ => Err(MailError::Refused {
            step,
            server_said: reply.reply_words(redactor),
        }),
    }
}

/// **The record against the send at the effect** (MCN §5): the account and generation it
/// was frozen for, and its sender, must be the account's now.
fn check_record(credentials: &MailCredentials, record: &SendRecord) -> Result<(), MailError> {
    if record.account_key() != &credentials.account {
        return Err(MailError::RecordMismatch {
            what: "the account it is sent from",
        });
    }
    if !record
        .envelope_sender()
        .eq_ignore_ascii_case(credentials.login.trim())
    {
        return Err(MailError::RecordMismatch { what: "the sender" });
    }
    Ok(())
}

/// **The message dot-stuffed** (RFC 5321 §4.5.2) and ended with `.`.
fn dot_stuffed(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len() + 64);
    for line in message.split_inclusive(|byte| *byte == b'\n') {
        if line.starts_with(b".") {
            out.push(b'.');
        }
        out.extend_from_slice(line);
    }
    if !out.ends_with(b"\r\n") {
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b".\r\n");
    out
}

/// **A session opened and logged in**, over the account's SMTP road: TLS (implicit, or
/// `STARTTLS` after the greeting), `EHLO` under TLS, and the login. The one road both a send
/// and a connection test take.
fn open_smtp_session<'w>(
    worker: &'w WorkerCtx,
    road: &MailRoad,
    credentials: &MailCredentials,
    redactor: &Redactor,
) -> Result<SecuredWire<'w>, MailError> {
    let server = &credentials.smtp;
    let peer = TlsPeer {
        host: &server.host,
        port: server.port,
    };
    let stream = match server.security {
        MailSecurity::Implicit => {
            let stream = TlsStream::connect(worker, peer, &road.trust, road.timeouts)
                .map_err(MailError::Tls)?;
            let mut secured = SecuredWire::over_stream(stream);
            read_smtp_greeting(&mut Wire::Secured(&mut secured), redactor)?;
            secured
        }
        MailSecurity::StartTls => {
            let mut failure = None;
            let upgraded =
                TlsStream::connect_upgrading(worker, peer, &road.trust, road.timeouts, |plain| {
                    ask_for_smtp_tls(&mut Wire::Clear(plain), credentials, redactor).map_err(
                        |error| {
                            let tls = as_tls(&error);
                            failure = Some(error);
                            tls
                        },
                    )
                });
            match upgraded {
                Ok(stream) => SecuredWire::over_stream(stream),
                Err(tls) => return Err(failure.unwrap_or(MailError::Tls(tls))),
            }
        }
    };
    let mut secured = stream;
    let mut wire = Wire::Secured(&mut secured);
    // What the server listed before TLS is thrown away (RFC 3207 §4.2).
    let extensions = say_hello(&mut wire, redactor)?;
    smtp_authenticate(&mut wire, &extensions, credentials, redactor)?;
    Ok(secured)
}

/// **Log in and leave** (0.5.0 T-05-CONNECTOR-ACCOUNTS): the send's own road as far as its
/// login, then `QUIT`. What Settings ▸ Connectors' Test asks of the outgoing server.
pub(crate) fn check_smtp_login(
    worker: &WorkerCtx,
    road: &MailRoad,
    credentials: &MailCredentials,
    redactor: &Redactor,
) -> Result<(), MailError> {
    let mut secured = open_smtp_session(worker, road, credentials, redactor)?;
    let _ = smtp_command(
        &mut Wire::Secured(&mut secured),
        "QUIT",
        b"QUIT
",
    );
    secured.close_secured();
    Ok(())
}

/// **Send the frozen message**, over the account's SMTP road.
pub(crate) fn send_frozen(
    worker: &WorkerCtx,
    road: &MailRoad,
    credentials: &MailCredentials,
    redactor: &Redactor,
    record: &SendRecord,
) -> Result<(), MailError> {
    check_record(credentials, record)?;
    let mut secured = open_smtp_session(worker, road, credentials, redactor)?;
    let mut wire = Wire::Secured(&mut secured);
    let step = "MAIL FROM";
    expect_code(
        smtp_command(
            &mut wire,
            step,
            format!("MAIL FROM:<{}>\r\n", record.envelope_sender()).as_bytes(),
        )?,
        250,
        step,
        redactor,
    )?;
    for recipient in record.recipients_shown() {
        let reply = smtp_command(
            &mut wire,
            "RCPT TO",
            format!("RCPT TO:<{recipient}>\r\n").as_bytes(),
        )?;
        if !matches!(reply.code, 250 | 251) {
            let _ = smtp_command(&mut wire, "QUIT", b"QUIT\r\n");
            secured.close_secured();
            return Err(MailError::RecipientRefused {
                recipient: recipient.clone(),
                server_said: reply.reply_words(redactor),
            });
        }
    }
    let ready = smtp_command(&mut wire, "DATA", b"DATA\r\n")?;
    if ready.code != 354 {
        let _ = smtp_command(&mut wire, "QUIT", b"QUIT\r\n");
        secured.close_secured();
        return Err(MailError::DataRefused {
            code: ready.code,
            server_said: ready.reply_words(redactor),
        });
    }
    let accepted = smtp_command(
        &mut wire,
        "the message",
        &dot_stuffed(record.message_bytes()),
    )?;
    if accepted.code != 250 {
        let _ = smtp_command(&mut wire, "QUIT", b"QUIT\r\n");
        secured.close_secured();
        return Err(MailError::DataRefused {
            code: accepted.code,
            server_said: accepted.reply_words(redactor),
        });
    }
    // The message is the server's now; `221` ends the session, and a server that leaves
    // without it changes nothing about the send.
    let _ = smtp_command(&mut wire, "QUIT", b"QUIT\r\n");
    secured.close_secured();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RED — **a line that starts with a dot is doubled**, and the message ends with the
    /// lone dot after a line end.
    #[test]
    fn the_message_is_dot_stuffed() {
        assert_eq!(dot_stuffed(b"a\r\n.b\r\n..c"), b"a\r\n..b\r\n...c\r\n.\r\n");
        assert_eq!(dot_stuffed(b".\r\n"), b"..\r\n.\r\n");
    }
}
