//! The mail clients against scripted IMAP and SMTP servers on this machine's loopback
//! (T-05-MAIL-CLIENTS), over the TLS socket's test fixture (`bt_platform::loopback_server::tls`,
//! T-05-TLS-SOCKET): a root and a leaf made for the test, trusted by the test's road only.
//! No test reaches the network (`docs/CONVENTIONS.md`, D-60). Every errand goes through the
//! door, [`MailErrands::begin_mail_errand`], and runs on its `folio-mail` worker.

use std::sync::{Arc, Condvar, Mutex, mpsc};

use super::writer::{MailAddress, MailDraft, SendRecord};
use super::*;

/// The login every test account has.
const LOGIN: &str = "reader@example.com";

/// The app password every test account has, spaced the way a provider shows one.
const PASSWORD: &str = "abcd efgh ijkl mnop";

/// **An app password with IMAP's two escaped characters in it**, which `LOGIN` sends as
/// `"…\"…\\…"`: a server that echoes the command echoes that form.
const QUOTED_PASSWORD: &str = "ab\"cd\\ef gh";

/// **Every form of `login` and `password`** a line must not carry: as they are, in base64
/// (SASL `PLAIN` and each alone), and as IMAP's quoted string carries them.
fn secret_forms_of(login: &str, password: &str) -> Vec<String> {
    use base64::Engine as _;
    let engine = base64::engine::general_purpose::STANDARD;
    let quoted = |value: &str| value.replace('\\', "\\\\").replace('"', "\\\"");
    vec![
        password.to_owned(),
        login.to_owned(),
        quoted(password),
        quoted(login),
        engine.encode(format!("\0{login}\0{password}")),
        engine.encode(login),
        engine.encode(password),
    ]
}

/// Asserts `text` carries none of the test account's secrets.
fn holds_no_secret(text: &str) {
    holds_none_of(text, &secret_forms_of(LOGIN, PASSWORD));
}

/// Asserts `text` carries none of `secrets`.
fn holds_none_of(text: &str, secrets: &[String]) {
    for secret in secrets {
        assert!(!text.contains(secret.as_str()), "a secret in {text:?}");
    }
}

/// **A door of the test's own**: its secret store a throwaway one in a scratch folder (a
/// keychain of the test's own on macOS, never the person's), which the door goes before.
struct TestDoor {
    errands: MailErrands,
    _folder: crate::test_support::ScratchFolder,
}

impl std::ops::Deref for TestDoor {
    type Target = MailErrands;

    fn deref(&self) -> &MailErrands {
        &self.errands
    }
}

/// A scratch folder of this module's own, for one door's secret store.
fn store_folder() -> crate::test_support::ScratchFolder {
    crate::test_support::ScratchFolder::create(
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tb-tests")
            .join(bt_testpath::unique_name("mail-secrets")),
    )
}

/// **A door on `road` with `note` for its lines**, its store in a scratch folder of its own.
fn door_noting(road: MailRoad, note: MailNote) -> TestDoor {
    let folder = store_folder();
    TestDoor {
        errands: MailErrands::on_road(
            road,
            bt_platform::secret_store::SecretStore::throwaway(&folder),
            note,
        ),
        _folder: folder,
    }
}

/// **A door whose store keeps `password` for the test account**, kept through the door's
/// own errand; its lines after that are kept for the test to read.
fn door_keeping(road: MailRoad, password: &str) -> (TestDoor, Arc<Mutex<Vec<String>>>) {
    let lines = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&lines);
    let door = door_noting(
        road,
        Arc::new(move |line: &str| kept.lock().unwrap().push(line.to_owned())),
    );
    keep_password(&door, password);
    lines.lock().unwrap().clear();
    (door, lines)
}

/// A door whose store keeps the test account's [`PASSWORD`].
fn door_on(road: MailRoad) -> (TestDoor, Arc<Mutex<Vec<String>>>) {
    door_keeping(road, PASSWORD)
}

/// **Keep `password` for the test account** through the door.
fn keep_password(errands: &MailErrands, password: &str) {
    let kept = run_errand(
        errands,
        account_on((1, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
        MailErrand::KeepPassword {
            password: MailSecret::from_pasted(password.to_owned()),
        },
    );
    assert!(matches!(kept, Ok(MailAnswer::PasswordKept)), "{kept:?}");
}

/// **Run one errand through the door** and wait for its answer, which its worker always
/// gives (or drops, which fails the test).
fn run_errand(
    errands: &MailErrands,
    account: MailAccount,
    errand: MailErrand,
) -> Result<MailAnswer, MailError> {
    let (sent, answered) = mpsc::channel();
    errands
        .begin_mail_errand(account, errand, move |outcome| {
            let _ = sent.send(outcome);
        })
        .expect("the door starts the errand");
    answered.recv().expect("the worker answers")
}

/// **The key the test account's app password is kept under.**
fn test_password_key() -> bt_platform::secret_store::SecretKey {
    bt_platform::secret_store::SecretKey::new(
        bt_platform::secret_store::SecretKind::Mail,
        "mail-test",
    )
    .expect("a key Folio would mint")
}

/// The test account on `localhost`'s two ports.
fn account_on(imap: (u16, MailSecurity), smtp: (u16, MailSecurity)) -> MailAccount {
    MailAccount {
        account: MailAccountKey {
            id: "mail-test".to_owned(),
            generation: 1,
        },
        login: LOGIN.to_owned(),
        password_key: test_password_key(),
        imap: MailServer {
            host: "localhost".to_owned(),
            port: imap.0,
            security: imap.1,
        },
        smtp: MailServer {
            host: "localhost".to_owned(),
            port: smtp.0,
            security: smtp.1,
        },
    }
}

/// A frozen send from the test account, at `generation`.
fn frozen_send(generation: u64) -> SendRecord {
    frozen_send_as("mail-test", generation, LOGIN)
}

/// A frozen send for the account `id` at `generation`, from `sender`.
fn frozen_send_as(id: &str, generation: u64, sender: &str) -> SendRecord {
    let draft = MailDraft {
        from: MailAddress {
            name: Some("Reader".to_owned()),
            address: sender.to_owned(),
        },
        to: vec![MailAddress {
            name: None,
            address: "friend@example.org".to_owned(),
        }],
        cc: vec![],
        bcc: vec![MailAddress {
            name: None,
            address: "quiet@example.org".to_owned(),
        }],
        subject: "周报".to_owned(),
        body: "Hello.\n.A line with a leading dot\nBye.".to_owned(),
        replying_to: None,
    };
    SendRecord::freeze(
        "op-test",
        &MailAccountKey {
            id: id.to_owned(),
            generation,
        },
        &draft,
        std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_796_292_000),
        7,
    )
    .expect("a plain draft freezes")
}

/// **A gate the door's diagnostics line waits at**: each errand's worker writes its line
/// before it gives its place back, so a closed gate holds every errand out, whatever its
/// connection did. Opened once, it lets every line through.
struct LineGate {
    open: Mutex<bool>,
    opened: Condvar,
}

impl LineGate {
    fn closed() -> Arc<Self> {
        Arc::new(Self {
            open: Mutex::new(false),
            opened: Condvar::new(),
        })
    }

    fn pass(&self) {
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
    }

    fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }

    fn close(&self) {
        *self.open.lock().unwrap() = false;
    }
}

/// RED — **the door's own cap**: one errand more than [`ERRANDS_CEILING`] is refused at
/// once, and the places are given back when the errands end. The errands are held out by
/// explicit synchronisation — their workers wait at a closed gate in the diagnostics line,
/// which comes before a place is given back — not by a connection that has not timed out
/// yet; each errand fails at once, against a port nobody listens on.
#[test]
fn the_door_refuses_one_errand_past_its_ceiling() {
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        listener.local_addr().unwrap().port()
    };
    let gate = LineGate::closed();
    let (written, lines_written) = mpsc::channel();
    let errands = {
        let gate = Arc::clone(&gate);
        door_noting(
            MailRoad {
                trust: TlsTrust::System,
                timeouts: TlsTimeouts::STANDARD,
            },
            Arc::new(move |line: &str| {
                let _ = written.send(line.to_owned());
                gate.pass();
            }),
        )
    };
    gate.open();
    keep_password(&errands, PASSWORD);
    lines_written.recv().unwrap();
    gate.close();
    let account = || {
        account_on(
            (port, MailSecurity::Implicit),
            (port, MailSecurity::Implicit),
        )
    };
    let (sent, answered) = mpsc::channel();
    for _ in 0..ERRANDS_CEILING {
        let sent = sent.clone();
        errands
            .begin_mail_errand(account(), MailErrand::Mailboxes, move |outcome| {
                let _ = sent.send(outcome);
            })
            .expect("under the ceiling");
    }
    // Every worker has run its errand and stands at the gate, its place still held.
    for _ in 0..ERRANDS_CEILING {
        lines_written.recv().unwrap();
    }
    let refused = errands.begin_mail_errand(account(), MailErrand::Mailboxes, |_| {
        panic!("a refused errand never answers")
    });
    assert_eq!(refused, Err(MailNotStarted::Busy));
    gate.open();
    drop(sent);
    let ended: Vec<_> = answered.iter().collect();
    assert_eq!(ended.len(), ERRANDS_CEILING);
    assert!(
        ended
            .iter()
            .all(|outcome| matches!(outcome, Err(MailError::Tls(_)))),
        "{ended:?}"
    );
    let (sent, answered) = mpsc::channel();
    errands
        .begin_mail_errand(account(), MailErrand::Mailboxes, move |outcome| {
            let _ = sent.send(outcome);
        })
        .expect("the places were given back");
    assert!(answered.recv().unwrap().is_err());
}

/// RED — **the diagnostics line of an errand is Folio's own words**: what, where, and the
/// failure's class — never a server's words, never who.
///
/// MUTATION (the review's P1): write the error's `Display` in the line instead of its class —
/// the line is not the class word and this goes red.
#[test]
fn the_errands_line_names_what_and_where_and_no_server_words() {
    let line = outcome_line(
        "read",
        "imap.example.org",
        &Err(MailError::PasswordRefused {
            server_said: ServerWords::redacted(format!("Invalid credentials for {LOGIN}")),
        }),
    );
    assert_eq!(
        line,
        "mail: read at imap.example.org: failed: password-refused"
    );
    let line = outcome_line(
        "send",
        "smtp.example.org",
        &Ok(MailAnswer::Sent {
            sent_copy: SentCopy::NotFiled(MailError::Refused {
                step: "filing the Sent copy",
                server_said: ServerWords::redacted("[TRYCREATE] no such mailbox".to_owned()),
            }),
        }),
    );
    assert_eq!(
        line,
        "mail: send at smtp.example.org: accepted, Sent copy not filed: refused"
    );
}

/// RED — **a server's words print as nothing**: an error's `Display` and `Debug` carry
/// none of them; only [`ServerWords::redacted_text`] gives them, to a caller that asks.
///
/// MUTATION (the review's P1): print the server's words in the error's `Display` — this goes
/// red.
#[test]
fn an_errors_printing_carries_no_server_words() {
    let error = MailError::DataRefused {
        code: 554,
        server_said: ServerWords::redacted("554 5.7.1 spam detected near here".to_owned()),
    };
    for printed in [error.to_string(), format!("{error:?}")] {
        assert!(!printed.contains("spam detected"), "{printed}");
    }
    let MailError::DataRefused { server_said, .. } = &error else {
        unreachable!()
    };
    assert_eq!(
        server_said.redacted_text(),
        "554 5.7.1 spam detected near here"
    );
}

/// A secret's `Debug` says what it is and never what it holds: an errand that carries the
/// pasted app password prints without it, and an account names only where it is kept.
#[test]
fn an_errand_prints_without_its_password() {
    let printed = format!(
        "{:?}",
        MailErrand::KeepPassword {
            password: MailSecret::from_pasted(PASSWORD.to_owned()),
        }
    );
    assert!(!printed.contains(PASSWORD), "{printed}");
    assert!(printed.contains("<app password>"));
    let printed = format!(
        "{:?}",
        account_on((993, MailSecurity::Implicit), (465, MailSecurity::Implicit))
    );
    assert!(!printed.contains(PASSWORD), "{printed}");
}

mod against_loopback_servers {
    use std::io::{Read, Write};
    use std::net::TcpStream;

    use bt_platform::ThreadPriority;
    use bt_platform::loopback_server::tls::{TestIdentity, TestSession, accept};
    use bt_platform::loopback_server::{Entry, Server};

    use super::*;

    // ── the servers' halves ─────────────────────────────────────────────────────────────

    /// **The server's side of a TLS session**: lines and bytes read through a buffer.
    struct Peer {
        session: TestSession,
        buffer: Vec<u8>,
        /// Every line the client ended with a bare line feed rather than `CRLF`.
        bare: Vec<String>,
    }

    impl Peer {
        fn over(session: TestSession) -> Self {
            Self {
                session,
                buffer: Vec::new(),
                bare: Vec::new(),
            }
        }

        /// Read more; `false` at the client's end.
        fn more(&mut self) -> bool {
            let mut chunk = [0u8; 4096];
            match self.session.read(&mut chunk) {
                Ok(0) | Err(_) => false,
                Ok(count) => {
                    self.buffer.extend_from_slice(&chunk[..count]);
                    true
                }
            }
        }

        /// One line, its line end taken off; `None` at the client's end.
        fn heard_line(&mut self) -> Option<String> {
            loop {
                if let Some(end) = self.buffer.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = self.buffer.drain(..=end).collect();
                    let text = String::from_utf8_lossy(&line);
                    let text = text.trim_end_matches(['\r', '\n']).to_owned();
                    if !line.ends_with(b"\r\n") {
                        self.bare.push(text.clone());
                    }
                    return Some(text);
                }
                if !self.more() {
                    return None;
                }
            }
        }

        /// Exactly `length` bytes, or what came before the client's end.
        fn heard_exactly(&mut self, length: usize) -> Vec<u8> {
            while self.buffer.len() < length {
                if !self.more() {
                    break;
                }
            }
            let length = length.min(self.buffer.len());
            self.buffer.drain(..length).collect()
        }

        fn say(&mut self, text: &str) {
            let _ = self.session.write_all(text.as_bytes());
        }

        fn say_bytes(&mut self, bytes: &[u8]) {
            let _ = self.session.write_all(bytes);
        }

        /// `close_notify`: the server's end of the session.
        fn end(mut self) {
            let _ = self.session.close_notify();
        }
    }

    /// One plaintext line, read a byte at a time so nothing after it is taken.
    fn plain_line(connection: &mut TcpStream) -> Option<String> {
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        loop {
            match connection.read(&mut byte) {
                Ok(0) | Err(_) => return None,
                Ok(_) if byte[0] == b'\n' => {
                    let text = String::from_utf8_lossy(&line);
                    return Some(text.trim_end_matches('\r').to_owned());
                }
                Ok(_) => line.push(byte[0]),
            }
        }
    }

    /// **An IMAP command and its literals**: a line that ends in `{n}` gets a go-ahead, its
    /// `n` bytes, and the line after them.
    fn heard_command(peer: &mut Peer) -> Option<(String, Vec<Vec<u8>>)> {
        let mut text = peer.heard_line()?;
        let mut literals = Vec::new();
        while let Some(open) = text.rfind('{').filter(|_| text.ends_with('}')) {
            let length: usize = text[open + 1..text.len() - 1]
                .trim_end_matches('+')
                .parse()
                .ok()?;
            peer.say("+ go ahead\r\n");
            literals.push(peer.heard_exactly(length));
            text.push_str("<literal>");
            text.push_str(&peer.heard_line()?);
        }
        Some((text, literals))
    }

    /// The tag and the command of a line, the command upper-cased.
    fn tag_and_command(line: &str) -> (String, String) {
        let (tag, command) = line.split_once(' ').unwrap_or((line, ""));
        (tag.to_owned(), command.to_ascii_uppercase())
    }

    /// **What a scripted IMAP server does.**
    #[derive(Clone)]
    struct ImapScript {
        /// `STARTTLS` on a plaintext greeting, rather than TLS from the first byte.
        starttls: bool,
        /// Its `CAPABILITY` before TLS.
        clear_capabilities: &'static str,
        /// Its `CAPABILITY` under TLS.
        capabilities: &'static str,
        /// Whether its greeting under TLS names its capabilities.
        greeting_names_capabilities: bool,
        /// A `NO` to the login, with these words.
        refuse_login: Option<String>,
        /// Bytes sent after the `OK` to `STARTTLS`, in the clear.
        inject_after_starttls: &'static [u8],
        /// The mailbox's messages, by UID.
        messages: Vec<(u32, Vec<u8>)>,
        /// Bytes sent for a `UID FETCH` instead of an answer, and then the session's end.
        fetch_answer: Option<Vec<u8>>,
        /// **Untagged lines sent before every answer under TLS** — an `[ALERT]`, the
        /// server's news — which the client must read past.
        noise: &'static str,
        /// **Bytes sent before the `LIST` answer** (a flood).
        before_list: Option<Vec<u8>>,
        /// **A flags-only `FETCH` of the same UID before each body**, as a server that
        /// tells of a flag change does (RFC 9051 §7.5.2).
        flags_before_body: bool,
        /// **The whole message whatever byte range was asked for.**
        ignore_range: bool,
    }

    impl ImapScript {
        fn implicit(capabilities: &'static str) -> Self {
            Self {
                starttls: false,
                clear_capabilities: "",
                capabilities,
                greeting_names_capabilities: true,
                refuse_login: None,
                inject_after_starttls: b"",
                messages: Vec::new(),
                fetch_answer: None,
                noise: "",
                before_list: None,
                flags_before_body: false,
                ignore_range: false,
            }
        }
    }

    /// **What a scripted server heard**: in the clear, under TLS, and what was appended.
    #[derive(Debug, Default)]
    struct Heard {
        clear: Vec<String>,
        secured: Vec<String>,
        /// The secured lines the client ended with a bare line feed (SMTP's server only).
        bare: Vec<String>,
        appended: Vec<Vec<u8>>,
        message: Vec<u8>,
    }

    fn clear_say(connection: &mut TcpStream, text: &[u8]) {
        let _ = connection.write_all(text);
    }

    /// **One IMAP connection, as `script` says.**
    fn serve_imap(
        connection: &mut TcpStream,
        identity: &TestIdentity,
        script: &ImapScript,
    ) -> Heard {
        let mut heard = Heard::default();
        if script.starttls {
            clear_say(connection, b"* OK IMAP ready\r\n");
            loop {
                let Some(line) = plain_line(connection) else {
                    return heard;
                };
                heard.clear.push(line.clone());
                let (tag, command) = tag_and_command(&line);
                if command == "CAPABILITY" {
                    clear_say(
                        connection,
                        format!(
                            "* CAPABILITY {}\r\n{tag} OK done\r\n",
                            script.clear_capabilities
                        )
                        .as_bytes(),
                    );
                } else if command == "STARTTLS" {
                    let mut answer = format!("{tag} OK begin TLS\r\n").into_bytes();
                    answer.extend_from_slice(script.inject_after_starttls);
                    clear_say(connection, &answer);
                    break;
                } else {
                    clear_say(
                        connection,
                        format!("{tag} BAD not in the clear\r\n").as_bytes(),
                    );
                }
            }
        }
        let Ok(session) = accept(connection, identity) else {
            return heard;
        };
        let mut peer = Peer::over(session);
        if !script.starttls {
            if script.greeting_names_capabilities {
                peer.say(&format!(
                    "* OK [CAPABILITY {}] ready\r\n",
                    script.capabilities
                ));
            } else {
                peer.say("* OK ready\r\n");
            }
        }
        loop {
            let Some((line, literals)) = heard_command(&mut peer) else {
                return heard;
            };
            heard.secured.push(line.clone());
            let (tag, command) = tag_and_command(&line);
            peer.say(script.noise);
            if command == "CAPABILITY" {
                peer.say(&format!(
                    "* CAPABILITY {}\r\n{tag} OK done\r\n",
                    script.capabilities
                ));
            } else if command.starts_with("LOGIN") || command.starts_with("AUTHENTICATE") {
                if command == "AUTHENTICATE PLAIN" {
                    peer.say("+ \r\n");
                    let Some(response) = peer.heard_line() else {
                        return heard;
                    };
                    heard.secured.push(response);
                }
                match &script.refuse_login {
                    Some(words) => {
                        peer.say(&format!("{tag} NO [AUTHENTICATIONFAILED] {words}\r\n"));
                    }
                    None => peer.say(&format!("{tag} OK logged in\r\n")),
                }
            } else if command.starts_with("LIST") {
                if let Some(flood) = &script.before_list {
                    peer.say_bytes(flood);
                }
                peer.say(&format!(
                    "* LIST (\\HasNoChildren) \"/\" INBOX\r\n\
                     * LIST (\\HasNoChildren \\Sent) \"/\" \"&XfJT0ZAB-\"\r\n\
                     {tag} OK listed\r\n"
                ));
            } else if command.starts_with("EXAMINE") {
                peer.say(&format!(
                    "* {} EXISTS\r\n{tag} OK [READ-ONLY] examined\r\n",
                    script.messages.len()
                ));
            } else if command.starts_with("UID SEARCH") {
                let uids: Vec<String> = script
                    .messages
                    .iter()
                    .map(|(uid, _)| uid.to_string())
                    .collect();
                peer.say(&format!(
                    "* SEARCH {}\r\n{tag} OK searched\r\n",
                    uids.join(" ")
                ));
            } else if command.starts_with("UID FETCH") {
                if let Some(raw) = &script.fetch_answer {
                    peer.say_bytes(raw);
                    peer.end();
                    return heard;
                }
                let set = command.split(' ').nth(2).unwrap_or_default();
                let peek: usize = command
                    .split("<0.")
                    .nth(1)
                    .and_then(|rest| rest.split('>').next())
                    .and_then(|number| number.parse().ok())
                    .unwrap_or(usize::MAX);
                for (index, (uid, bytes)) in script.messages.iter().enumerate() {
                    if !set.split(',').any(|asked| asked == uid.to_string()) {
                        continue;
                    }
                    if script.flags_before_body {
                        peer.say(&format!(
                            "* {} FETCH (UID {uid} FLAGS (\\Seen))\r\n",
                            index + 1
                        ));
                    }
                    let sent = if script.ignore_range {
                        &bytes[..]
                    } else {
                        &bytes[..bytes.len().min(peek)]
                    };
                    peer.say(&format!(
                        "* {} FETCH (UID {uid} RFC822.SIZE {} BODY[]<0> {{{}}}\r\n",
                        index + 1,
                        bytes.len(),
                        sent.len()
                    ));
                    peer.say_bytes(sent);
                    peer.say(")\r\n");
                }
                peer.say(&format!("{tag} OK fetched\r\n"));
            } else if command.starts_with("APPEND") {
                heard.appended.extend(literals);
                peer.say(&format!("{tag} OK [APPENDUID 1 9] appended\r\n"));
            } else if command == "LOGOUT" {
                peer.say(&format!("* BYE logging out\r\n{tag} OK done\r\n"));
                peer.end();
                return heard;
            } else {
                peer.say(&format!("{tag} BAD unknown\r\n"));
            }
        }
    }

    /// **What a scripted SMTP server does.**
    #[derive(Clone)]
    struct SmtpScript {
        starttls: bool,
        clear_extensions: &'static [&'static str],
        extensions: &'static [&'static str],
        inject_after_starttls: &'static [u8],
        /// A `535` to the login, with these words.
        refuse_login: Option<String>,
        /// The reply to `DATA`.
        data_reply: &'static str,
        /// The reply to the message.
        message_reply: &'static str,
    }

    impl SmtpScript {
        fn implicit() -> Self {
            Self {
                starttls: false,
                clear_extensions: &[],
                extensions: &["8BITMIME", "AUTH PLAIN LOGIN"],
                inject_after_starttls: b"",
                refuse_login: None,
                data_reply: "354 go ahead",
                message_reply: "250 2.0.0 queued",
            }
        }
    }

    /// An `EHLO` reply listing `extensions`.
    fn hello_reply(extensions: &[&str]) -> String {
        let mut lines = vec!["smtp.example.org".to_owned()];
        lines.extend(extensions.iter().map(|extension| (*extension).to_owned()));
        let last = lines.len() - 1;
        lines
            .iter()
            .enumerate()
            .map(|(index, line)| format!("250{}{line}\r\n", if index == last { ' ' } else { '-' }))
            .collect()
    }

    /// **One SMTP connection, as `script` says.**
    fn serve_smtp(
        connection: &mut TcpStream,
        identity: &TestIdentity,
        script: &SmtpScript,
    ) -> Heard {
        let mut heard = Heard::default();
        if script.starttls {
            clear_say(connection, b"220 smtp.example.org ESMTP\r\n");
            loop {
                let Some(line) = plain_line(connection) else {
                    return heard;
                };
                heard.clear.push(line.clone());
                let upper = line.to_ascii_uppercase();
                if upper.starts_with("EHLO") {
                    clear_say(connection, hello_reply(script.clear_extensions).as_bytes());
                } else if upper == "STARTTLS" {
                    let mut answer = b"220 2.0.0 go ahead\r\n".to_vec();
                    answer.extend_from_slice(script.inject_after_starttls);
                    clear_say(connection, &answer);
                    break;
                } else {
                    clear_say(connection, b"530 5.7.0 STARTTLS first\r\n");
                }
            }
        }
        let Ok(session) = accept(connection, identity) else {
            return heard;
        };
        let mut peer = Peer::over(session);
        if !script.starttls {
            peer.say("220 smtp.example.org ESMTP\r\n");
        }
        loop {
            let Some(line) = peer.heard_line() else {
                return heard;
            };
            heard.secured.push(line.clone());
            heard.bare.append(&mut peer.bare);
            let upper = line.to_ascii_uppercase();
            let login_reply = |refuse: &Option<String>| match refuse {
                Some(words) => format!("535 5.7.8 {words}\r\n"),
                None => "235 2.7.0 accepted\r\n".to_owned(),
            };
            if upper.starts_with("EHLO") {
                peer.say(&hello_reply(script.extensions));
            } else if upper.starts_with("AUTH PLAIN") {
                peer.say(&login_reply(&script.refuse_login));
            } else if upper == "AUTH LOGIN" {
                peer.say("334 VXNlcm5hbWU6\r\n");
                let Some(user) = peer.heard_line() else {
                    return heard;
                };
                heard.secured.push(user);
                peer.say("334 UGFzc3dvcmQ6\r\n");
                let Some(password) = peer.heard_line() else {
                    return heard;
                };
                heard.secured.push(password);
                peer.say(&login_reply(&script.refuse_login));
            } else if upper.starts_with("MAIL FROM") || upper.starts_with("RCPT TO") {
                peer.say("250 2.1.0 ok\r\n");
            } else if upper == "DATA" {
                peer.say(&format!("{}\r\n", script.data_reply));
                if !script.data_reply.starts_with("354") {
                    continue;
                }
                loop {
                    let Some(line) = peer.heard_line() else {
                        return heard;
                    };
                    if line == "." {
                        break;
                    }
                    let line = line.strip_prefix('.').unwrap_or(&line);
                    heard.message.extend_from_slice(line.as_bytes());
                    heard.message.extend_from_slice(b"\r\n");
                }
                peer.say(&format!("{}\r\n", script.message_reply));
            } else if upper == "QUIT" {
                peer.say("221 2.0.0 bye\r\n");
                peer.end();
                return heard;
            } else {
                peer.say("502 5.5.2 unknown\r\n");
            }
        }
    }

    /// A server answering every connection with `serve`.
    fn server_of(serve: impl FnMut(&mut TcpStream) -> Heard + Send + 'static) -> Server<Heard> {
        let mut serve = serve;
        Server::start(
            "mail-test-server",
            ThreadPriority::Normal,
            move |connection, _| serve(connection),
        )
        .expect("a loopback server")
    }

    /// What each connection of a stopped server heard.
    fn heard_by(server: Server<Heard>) -> Vec<Heard> {
        server
            .stop()
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Served(heard) => Some(heard),
                _ => None,
            })
            .collect()
    }

    /// An IMAP server for `script`, and the road that trusts it.
    fn imap_server(script: ImapScript) -> (Server<Heard>, MailRoad) {
        let identity = Arc::new(TestIdentity::for_host("localhost"));
        let road = MailRoad {
            trust: identity.trust(),
            timeouts: TlsTimeouts::STANDARD,
        };
        let server = server_of(move |connection| serve_imap(connection, &identity, &script));
        (server, road)
    }

    /// An SMTP server for `script`, and the road that trusts it.
    fn smtp_server(script: SmtpScript) -> (Server<Heard>, MailRoad) {
        let identity = Arc::new(TestIdentity::for_host("localhost"));
        let road = MailRoad {
            trust: identity.trust(),
            timeouts: TlsTimeouts::STANDARD,
        };
        let server = server_of(move |connection| serve_smtp(connection, &identity, &script));
        (server, road)
    }

    /// A message of `body_lines` lines, as a server holds it.
    fn stored_message(subject: &str, body: &str) -> Vec<u8> {
        format!(
            "From: =?UTF-8?B?5byg5LiJ?= <zhang@example.org>\r\n\
             Subject: {subject}\r\n\
             Date: Thu, 3 Dec 2026 09:00:00 +0000\r\n\
             Content-Type: text/plain; charset=utf-8\r\n\
             \r\n\
             {body}\r\n"
        )
        .into_bytes()
    }

    // ── IMAP ────────────────────────────────────────────────────────────────────────────

    /// RED — **the happy road**: over implicit TLS, `AUTHENTICATE PLAIN` with an initial
    /// response, the mailboxes listed (a modified UTF-7 name read), a search answered newest
    /// first and each found message fetched with `BODY.PEEK` up to the summary's bound, and a
    /// message read up to the read's bound — the mailbox opened with `EXAMINE`, nothing
    /// stored, nothing expunged, and no secret in any line the door wrote.
    ///
    /// MUTATION (the plan's "unbounded fetch"): fetch `BODY.PEEK[]` with no byte range — the
    /// range assertions fail and the long message is read whole.
    #[test]
    fn imap_lists_searches_and_reads_read_only_and_bounded() {
        let long_body = "x".repeat(usize::try_from(SUMMARY_PEEK).unwrap() * 2);
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN SASL-IR");
        script.messages = vec![
            (11, stored_message("first", "Older words.")),
            (12, stored_message("=?UTF-8?Q?second?=", &long_body)),
        ];
        let (server, road) = imap_server(script);
        let port = server.port();
        let account = || account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit));
        let (errands, lines) = door_on(road);

        let Ok(MailAnswer::Mailboxes(mailboxes)) =
            run_errand(&errands, account(), MailErrand::Mailboxes)
        else {
            panic!("the mailboxes are listed");
        };
        assert_eq!(mailboxes.len(), 2);
        assert_eq!(mailboxes[1].shown, "已发送");
        assert!(mailboxes[1].is_sent_mailbox());

        let found = run_errand(
            &errands,
            account(),
            MailErrand::Search {
                mailbox: "INBOX".to_owned(),
                query: MailQuery {
                    subject: Some("周".to_owned()),
                    ..MailQuery::default()
                },
                limit: 10,
            },
        );
        let Ok(MailAnswer::Found(found)) = found else {
            panic!("a search answers: {found:?}");
        };
        assert_eq!(
            found.iter().map(|one| one.uid).collect::<Vec<_>>(),
            vec![12, 11],
            "the newest first"
        );
        assert_eq!(found[0].subject, "second");
        assert_eq!(found[1].from, "张三 <zhang@example.org>");
        assert_eq!(found[1].snippet, "Older words.");

        let read = run_errand(
            &errands,
            account(),
            MailErrand::Read {
                mailbox: "INBOX".to_owned(),
                uid: 12,
            },
        );
        let Ok(MailAnswer::Read(message)) = read else {
            panic!("a message is read: {read:?}");
        };
        assert_eq!(message.uid, Some(12));
        assert_eq!(message.text.as_ref().unwrap().text.trim_end(), long_body);
        assert!(!message.truncated);

        let heard = heard_by(server);
        assert_eq!(heard.len(), 3, "one connection per errand");
        let commands: Vec<&String> = heard.iter().flat_map(|one| &one.secured).collect();
        let search = commands
            .iter()
            .find(|line| line.contains("UID SEARCH"))
            .expect("a search was sent");
        assert!(
            search.contains("CHARSET UTF-8 SUBJECT {3}"),
            "words outside ASCII go as a literal: {search}"
        );
        let fetches: Vec<&&String> = commands
            .iter()
            .filter(|line| line.contains("UID FETCH"))
            .collect();
        assert_eq!(fetches.len(), 2);
        assert!(
            fetches[0].contains("UID FETCH 12,11 (UID RFC822.SIZE BODY.PEEK[]<0.16384>)"),
            "{}",
            fetches[0]
        );
        assert!(
            fetches[1].contains(&format!("BODY.PEEK[]<0.{MESSAGE_CEILING}>")),
            "{}",
            fetches[1]
        );
        assert!(found[0].snippet.len() <= model::SNIPPET_CEILING);
        for command in &commands {
            let upper = command.to_ascii_uppercase();
            for word in [
                " SELECT ", " STORE ", " EXPUNGE", " COPY ", " MOVE ", " DELETE ",
            ] {
                assert!(!upper.contains(word), "a read-only session sent {command}");
            }
        }
        assert!(
            commands
                .iter()
                .any(|line| line.contains("EXAMINE \"INBOX\""))
        );
        for line in lines.lock().unwrap().iter() {
            holds_no_secret(line);
        }
    }

    /// RED — **a message larger than the fetch's bound is cut and says so**: a summary of a
    /// message past [`SUMMARY_PEEK`] is marked `cut` and one within it is not, and a read of a
    /// message past [`MESSAGE_CEILING`] is marked `truncated`, its text as far as it came.
    #[test]
    fn a_message_past_the_fetch_bound_is_marked_cut() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN SASL-IR");
        let big = "y".repeat(usize::try_from(SUMMARY_PEEK).unwrap() * 3);
        let past_the_read = "w".repeat(usize::try_from(MESSAGE_CEILING).unwrap() + 4096);
        script.messages = vec![
            (5, stored_message("small", "A few words.")),
            (6, stored_message("big", &big)),
            (7, stored_message("past the read", &past_the_read)),
        ];
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let found = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Search {
                mailbox: "INBOX".to_owned(),
                query: MailQuery::default(),
                limit: 5,
            },
        );
        let Ok(MailAnswer::Found(found)) = found else {
            panic!("a search answers: {found:?}");
        };
        assert_eq!(
            found.iter().map(|one| one.uid).collect::<Vec<_>>(),
            vec![7, 6, 5]
        );
        assert!(found[1].cut, "the big one was fetched only in part");
        assert_eq!(found[1].snippet.chars().count(), model::SNIPPET_CEILING);
        assert!(!found[2].cut, "the small one came whole");
        let read = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Read {
                mailbox: "INBOX".to_owned(),
                uid: 7,
            },
        );
        let Ok(MailAnswer::Read(message)) = read else {
            panic!("a message is read: {read:?}");
        };
        assert!(message.truncated, "read past the read's own bound");
        let text = message.text.expect("its text, as far as it came");
        assert!(text.text.len() < usize::try_from(MESSAGE_CEILING).unwrap());
        assert!(text.text.starts_with("www"));
        let heard = heard_by(server);
        assert!(
            heard
                .iter()
                .flat_map(|one| &one.secured)
                .any(|line| line.contains(&format!("BODY.PEEK[]<0.{MESSAGE_CEILING}>"))),
            "the read asked for its bound"
        );
    }

    /// RED — **over `STARTTLS`, nothing but the capability question and `STARTTLS` is said in
    /// the clear**, and the login — `LOGIN` with the spaced app password quoted — comes under
    /// TLS, after the server's capabilities are asked again.
    #[test]
    fn imap_over_starttls_logs_in_only_under_tls() {
        let mut script = ImapScript::implicit("IMAP4rev1");
        script.starttls = true;
        script.clear_capabilities = "IMAP4rev1 STARTTLS LOGINDISABLED";
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let listed = run_errand(
            &errands,
            account_on((port, MailSecurity::StartTls), (1, MailSecurity::Implicit)),
            MailErrand::Mailboxes,
        );
        assert!(matches!(listed, Ok(MailAnswer::Mailboxes(_))), "{listed:?}");
        let heard = heard_by(server);
        assert_eq!(heard[0].clear, vec!["s1 CAPABILITY", "s2 STARTTLS"]);
        assert_eq!(heard[0].secured[0], "a1 CAPABILITY");
        assert_eq!(
            heard[0].secured[1],
            format!("a2 LOGIN \"{LOGIN}\" \"{PASSWORD}\"")
        );
    }

    /// RED — **a server that offers no `STARTTLS` on the upgrade road is refused, and no
    /// login is sent in the clear.**
    ///
    /// MUTATION (the plan's "allow LOGIN before TLS"): log in on the plaintext dialogue when
    /// `STARTTLS` is missing — the server hears a login in the clear.
    #[test]
    fn imap_without_starttls_is_refused_before_a_login() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN");
        script.starttls = true;
        script.clear_capabilities = "IMAP4rev1 AUTH=PLAIN";
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, lines) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::StartTls), (1, MailSecurity::Implicit)),
            MailErrand::Mailboxes,
        );
        assert_eq!(
            outcome.unwrap_err(),
            MailError::NoTls {
                host: "localhost".to_owned()
            }
        );
        let heard = heard_by(server);
        let clear: Vec<&String> = heard.iter().flat_map(|one| &one.clear).collect();
        assert!(
            clear
                .iter()
                .all(|line| !line.contains("LOGIN") && !line.contains("AUTHENTICATE")),
            "a login in the clear: {clear:?}"
        );
        for line in &clear {
            holds_no_secret(line);
        }
        for line in lines.lock().unwrap().iter() {
            holds_no_secret(line);
        }
    }

    /// RED — **the capabilities a server claims before TLS are thrown away**: before TLS it
    /// lists `AUTH=PLAIN`, under TLS it lists no login at all, and the client sends none.
    #[test]
    fn imap_capabilities_claimed_before_tls_are_not_trusted_after_it() {
        let mut script = ImapScript::implicit("IMAP4rev1 LOGINDISABLED");
        script.starttls = true;
        script.clear_capabilities = "IMAP4rev1 STARTTLS AUTH=PLAIN SASL-IR";
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::StartTls), (1, MailSecurity::Implicit)),
            MailErrand::Mailboxes,
        );
        assert_eq!(outcome.unwrap_err(), MailError::NoLoginOffered);
        let heard = heard_by(server);
        assert!(
            heard[0]
                .secured
                .iter()
                .all(|line| !line.contains("AUTHENTICATE") && !line.contains("LOGIN ")),
            "{:?}",
            heard[0].secured
        );
    }

    /// RED — **an answer split into the plaintext after `STARTTLS` is refused** (CVE-2011-0411):
    /// the injected line is never read as the encrypted stream's.
    #[test]
    fn imap_response_split_after_starttls_is_refused() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN");
        script.starttls = true;
        script.clear_capabilities = "IMAP4rev1 STARTTLS";
        script.inject_after_starttls = b"* OK [CAPABILITY IMAP4rev1 AUTH=PLAIN] injected\r\n";
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::StartTls), (1, MailSecurity::Implicit)),
            MailErrand::Mailboxes,
        );
        assert_eq!(
            outcome.unwrap_err(),
            MailError::Tls(bt_platform::tls::TlsError::PlaintextBeforeHandshake)
        );
        drop(heard_by(server));
    }

    /// RED — **a refused app password is named as one that no longer works**, and the
    /// server's words, which echo the login and the password back, reach neither the error
    /// nor the log line with them in it.
    ///
    /// MUTATION (the brief's plant (c)): take the redactor out of the server's words — the
    /// password and the login appear in the error and in the log line.
    #[test]
    fn imap_refused_password_is_named_and_its_echo_redacted() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN");
        script.refuse_login = Some(format!("Invalid credentials for {LOGIN} ({PASSWORD})"));
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, lines) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Mailboxes,
        );
        let error = outcome.unwrap_err();
        let MailError::PasswordRefused { server_said } = &error else {
            panic!("a refused password, not {error:?}");
        };
        assert_eq!(
            error.to_string(),
            "the server refused the password: an app password that no longer works"
        );
        assert!(
            server_said
                .redacted_text()
                .contains("Invalid credentials for <redacted>"),
            "{}",
            server_said.redacted_text()
        );
        holds_no_secret(server_said.redacted_text());
        holds_no_secret(&format!("{error:?}"));
        let lines = lines.lock().unwrap();
        assert_eq!(
            lines.as_slice(),
            ["mail: mailboxes at localhost: failed: password-refused"]
        );
        drop(heard_by(server));
    }

    /// RED — **a password with `"` and `\` in it, sent by `LOGIN` as IMAP's quoted string and
    /// echoed back in that escaped form, reaches nothing**: not the error's words, not its
    /// `Debug`, not the diagnostics line, and not the server's words kept for a caller.
    ///
    /// MUTATION (the review's P1): leave the quoted form out of the redactor's needles — the
    /// kept words carry the escaped password and this goes red.
    #[test]
    fn imap_refused_quoted_password_echo_is_redacted() {
        let escaped = QUOTED_PASSWORD.replace('\\', "\\\\").replace('"', "\\\"");
        let mut script = ImapScript::implicit("IMAP4rev1");
        script.refuse_login = Some(format!(
            "LOGIN \"{LOGIN}\" \"{escaped}\" is not a valid login"
        ));
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, lines) = door_keeping(road, QUOTED_PASSWORD);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Mailboxes,
        );
        let error = outcome.unwrap_err();
        let MailError::PasswordRefused { server_said } = &error else {
            panic!("a refused password, not {error:?}");
        };
        let secrets = secret_forms_of(LOGIN, QUOTED_PASSWORD);
        holds_none_of(server_said.redacted_text(), &secrets);
        assert!(
            server_said.redacted_text().contains("is not a valid login"),
            "{}",
            server_said.redacted_text()
        );
        holds_none_of(&error.to_string(), &secrets);
        holds_none_of(&format!("{error:?}"), &secrets);
        for line in lines.lock().unwrap().iter() {
            holds_none_of(line, &secrets);
        }
        let heard = heard_by(server);
        assert!(
            heard[0]
                .secured
                .iter()
                .any(|line| line.contains(&format!("LOGIN \"{LOGIN}\" \"{escaped}\""))),
            "the password went as a quoted string: {:?}",
            heard[0].secured
        );
    }

    /// RED — **status responses are text, never tokens**: an `[ALERT]` with an unmatched `"`,
    /// a `NO` warning, the server's `EXISTS` and `FLAGS` news, interleaved before every answer,
    /// are read past; the mailboxes and the message come whole.
    ///
    /// MUTATION (the review's P2): tokenize every untagged response before classifying it —
    /// the unmatched quote is "a quoted string with no end" and this goes red.
    #[test]
    fn imap_status_text_interleaved_with_answers_is_read_as_text() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN SASL-IR");
        script.noise = "* OK [ALERT] unmatched \" in status text\r\n\
                        * NO [ALERT] quota at 95% \"\r\n\
                        * 7 EXISTS\r\n\
                        * FLAGS (\\Seen \\Answered)\r\n";
        script.messages = vec![(5, stored_message("noisy", "Still read."))];
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let account = || account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit));
        let listed = run_errand(&errands, account(), MailErrand::Mailboxes);
        let Ok(MailAnswer::Mailboxes(mailboxes)) = listed else {
            panic!("the mailboxes are listed: {listed:?}");
        };
        assert_eq!(mailboxes.len(), 2);
        let read = run_errand(
            &errands,
            account(),
            MailErrand::Read {
                mailbox: "INBOX".to_owned(),
                uid: 5,
            },
        );
        let Ok(MailAnswer::Read(message)) = read else {
            panic!("the message is read: {read:?}");
        };
        assert_eq!(message.text.unwrap().text.trim_end(), "Still read.");
        drop(heard_by(server));
    }

    /// RED — **a flood of empty lines is no IMAP response, and is refused at the first**,
    /// before anything of it is kept; and a flood of well-formed status lines the command
    /// did not ask for is read past and kept nowhere.
    ///
    /// MUTATION (the review's P1): keep every response that is not the completion — the
    /// empty line is kept as one and the listing answers instead of the refusal.
    #[test]
    fn imap_floods_before_an_answer_are_refused_or_dropped() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN SASL-IR");
        script.before_list = Some(b"\r\n".repeat(512 * 1024));
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Mailboxes,
        );
        assert_eq!(
            outcome.unwrap_err(),
            MailError::Garbled {
                step: "listing the mailboxes",
                what: "a response that is not one of IMAP's"
            }
        );
        drop(heard_by(server));

        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN SASL-IR");
        script.before_list = Some(b"* OK still here\r\n".repeat(64 * 1024));
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Mailboxes,
        );
        assert!(
            matches!(&outcome, Ok(MailAnswer::Mailboxes(found)) if found.len() == 2),
            "{outcome:?}"
        );
        drop(heard_by(server));
    }

    /// RED — **a flags-only `FETCH` of the UID asked for is not the message**: it comes before
    /// the body, and the message read and the summary found are the body's.
    ///
    /// MUTATION (the review's P2): keep a FETCH with a UID and no body as the message — the
    /// first match is the empty one and this goes red.
    #[test]
    fn imap_flags_only_fetch_before_the_body_is_not_the_message() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN SASL-IR");
        script.flags_before_body = true;
        script.messages = vec![(5, stored_message("flagged", "The body."))];
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let account = || account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit));
        let read = run_errand(
            &errands,
            account(),
            MailErrand::Read {
                mailbox: "INBOX".to_owned(),
                uid: 5,
            },
        );
        let Ok(MailAnswer::Read(message)) = read else {
            panic!("the message is read: {read:?}");
        };
        assert_eq!(message.headers.subject, "flagged");
        assert_eq!(message.text.unwrap().text.trim_end(), "The body.");
        let found = run_errand(
            &errands,
            account(),
            MailErrand::Search {
                mailbox: "INBOX".to_owned(),
                query: MailQuery::default(),
                limit: 5,
            },
        );
        let Ok(MailAnswer::Found(found)) = found else {
            panic!("a search answers: {found:?}");
        };
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].subject, "flagged");
        assert_eq!(found[0].snippet, "The body.");
        drop(heard_by(server));
    }

    /// RED — **a server that ignores the byte range is refused before the body is kept**: a
    /// summary asks for [`SUMMARY_PEEK`] bytes and the server sends three times that.
    ///
    /// MUTATION (the review's P2): read the FETCH's literals against [`LITERAL_CEILING`]
    /// alone — the oversized body is kept and the search answers.
    #[test]
    fn imap_body_past_the_asked_range_is_refused_on_receipt() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN SASL-IR");
        script.ignore_range = true;
        let message = stored_message(
            "large",
            &"z".repeat(usize::try_from(SUMMARY_PEEK).unwrap() * 3),
        );
        let length = message.len() as u64;
        script.messages = vec![(5, message)];
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Search {
                mailbox: "INBOX".to_owned(),
                query: MailQuery::default(),
                limit: 5,
            },
        );
        assert_eq!(outcome.unwrap_err(), MailError::LiteralTooLong { length });
        drop(heard_by(server));
    }

    /// RED — **a literal cut short by the server's end is a cut answer**, not a short
    /// message.
    #[test]
    fn imap_truncated_literal_is_a_cut_answer() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN");
        let mut raw = b"* 1 FETCH (UID 5 RFC822.SIZE 500 BODY[]<0> {500}\r\n".to_vec();
        raw.extend_from_slice(&[b'z'; 100]);
        script.fetch_answer = Some(raw);
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Read {
                mailbox: "INBOX".to_owned(),
                uid: 5,
            },
        );
        assert_eq!(outcome.unwrap_err(), MailError::Cut { step: "fetching" });
        drop(heard_by(server));
    }

    /// RED — **a literal announced past the ceiling is refused before a byte of it is read**
    /// or a buffer is sized for it.
    ///
    /// MUTATION (the brief's plant (b)): drop the ceiling check — the client reads on, meets
    /// the server's end, and answers a cut answer instead of the refusal.
    #[test]
    fn imap_literal_past_the_ceiling_is_refused_unread() {
        let mut script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN");
        let length = LITERAL_CEILING + 1;
        let mut raw = format!("* 1 FETCH (UID 5 RFC822.SIZE {length} BODY[]<0> {{{length}}}\r\n")
            .into_bytes();
        raw.extend_from_slice(&[b'z'; 4096]);
        script.fetch_answer = Some(raw);
        let (server, road) = imap_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit)),
            MailErrand::Read {
                mailbox: "INBOX".to_owned(),
                uid: 5,
            },
        );
        assert_eq!(outcome.unwrap_err(), MailError::LiteralTooLong { length });
        drop(heard_by(server));
    }

    // ── SMTP ────────────────────────────────────────────────────────────────────────────

    /// RED — **the happy road, and the Sent copy**: over implicit TLS, `AUTH PLAIN`, the
    /// envelope's sender and every recipient (Bcc included), and the frozen message received
    /// byte for byte (dot-stuffing undone); then the same bytes appended to the Sent
    /// mailbox over IMAP.
    #[test]
    fn smtp_sends_the_frozen_message_and_files_its_sent_copy() {
        let identity = Arc::new(TestIdentity::for_host("localhost"));
        let road = MailRoad {
            trust: identity.trust(),
            timeouts: TlsTimeouts::STANDARD,
        };
        let smtp_identity = Arc::clone(&identity);
        let smtp = server_of(move |connection| {
            serve_smtp(connection, &smtp_identity, &SmtpScript::implicit())
        });
        let imap_script = ImapScript::implicit("IMAP4rev1 AUTH=PLAIN");
        let imap = server_of(move |connection| serve_imap(connection, &identity, &imap_script));
        let (errands, lines) = door_on(road);
        let record = frozen_send(1);
        let outcome = run_errand(
            &errands,
            account_on(
                (imap.port(), MailSecurity::Implicit),
                (smtp.port(), MailSecurity::Implicit),
            ),
            MailErrand::Send {
                record: record.clone(),
                sent_copy: Some("&XfJT0ZAB-".to_owned()),
            },
        );
        assert!(
            matches!(
                outcome,
                Ok(MailAnswer::Sent {
                    sent_copy: SentCopy::Filed
                })
            ),
            "{outcome:?}"
        );
        let sent = heard_by(smtp);
        assert_eq!(sent.len(), 1);
        let secured = &sent[0].secured;
        assert_eq!(secured[0], "EHLO [127.0.0.1]");
        assert!(secured[1].starts_with("AUTH PLAIN "));
        assert_eq!(
            &secured[2..5],
            [
                format!("MAIL FROM:<{LOGIN}>"),
                "RCPT TO:<friend@example.org>".to_owned(),
                "RCPT TO:<quiet@example.org>".to_owned(),
            ]
        );
        assert_eq!(sent[0].message, record.message_bytes());
        assert_eq!(secured.last().map(String::as_str), Some("QUIT"));
        let filed = heard_by(imap);
        assert_eq!(filed[0].appended, vec![record.message_bytes().to_vec()]);
        assert!(
            filed[0]
                .secured
                .iter()
                .any(|line| line.starts_with("a2 APPEND \"&XfJT0ZAB-\" (\\Seen) {")),
            "{:?}",
            filed[0].secured
        );
        for line in lines.lock().unwrap().iter() {
            holds_no_secret(line);
        }
    }

    /// RED — **over `STARTTLS` on 587, only `EHLO` and `STARTTLS` are said in the clear**, and
    /// `AUTH LOGIN` (the server's only mechanism under TLS) logs in under TLS.
    #[test]
    fn smtp_over_starttls_logs_in_only_under_tls() {
        let mut script = SmtpScript::implicit();
        script.starttls = true;
        script.clear_extensions = &["STARTTLS", "AUTH PLAIN"];
        script.extensions = &["AUTH LOGIN"];
        let (server, road) = smtp_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((1, MailSecurity::Implicit), (port, MailSecurity::StartTls)),
            MailErrand::Send {
                record: frozen_send(1),
                sent_copy: None,
            },
        );
        assert!(
            matches!(
                outcome,
                Ok(MailAnswer::Sent {
                    sent_copy: SentCopy::NotAsked
                })
            ),
            "{outcome:?}"
        );
        let heard = heard_by(server);
        assert_eq!(heard[0].clear, vec!["EHLO [127.0.0.1]", "STARTTLS"]);
        assert_eq!(&heard[0].secured[..2], ["EHLO [127.0.0.1]", "AUTH LOGIN"]);
    }

    /// RED — **an SMTP server that offers no `STARTTLS` on 587 is refused, and nothing of the
    /// login is sent in the clear.**
    ///
    /// MUTATION (the plan's "allow LOGIN before TLS"): log in on the plaintext dialogue when
    /// `STARTTLS` is missing — the server hears `AUTH` in the clear.
    #[test]
    fn smtp_without_starttls_is_refused_before_a_login() {
        let mut script = SmtpScript::implicit();
        script.starttls = true;
        script.clear_extensions = &["AUTH PLAIN LOGIN"];
        let (server, road) = smtp_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((1, MailSecurity::Implicit), (port, MailSecurity::StartTls)),
            MailErrand::Send {
                record: frozen_send(1),
                sent_copy: None,
            },
        );
        assert_eq!(
            outcome.unwrap_err(),
            MailError::NoTls {
                host: "localhost".to_owned()
            }
        );
        let heard = heard_by(server);
        for line in heard.iter().flat_map(|one| &one.clear) {
            assert!(!line.to_ascii_uppercase().starts_with("AUTH"), "{line}");
            holds_no_secret(line);
        }
    }

    /// RED — **a reply split into the plaintext after `STARTTLS` is refused**, never read as
    /// the encrypted stream's.
    #[test]
    fn smtp_response_split_after_starttls_is_refused() {
        let mut script = SmtpScript::implicit();
        script.starttls = true;
        script.clear_extensions = &["STARTTLS"];
        script.inject_after_starttls = b"250-smtp.example.org\r\n250 AUTH PLAIN\r\n";
        let (server, road) = smtp_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((1, MailSecurity::Implicit), (port, MailSecurity::StartTls)),
            MailErrand::Send {
                record: frozen_send(1),
                sent_copy: None,
            },
        );
        assert_eq!(
            outcome.unwrap_err(),
            MailError::Tls(bt_platform::tls::TlsError::PlaintextBeforeHandshake)
        );
        drop(heard_by(server));
    }

    /// RED — **an SMTP server that lists no login under TLS gets no mail**: the client does
    /// not send through a server that takes mail without a login.
    #[test]
    fn smtp_without_a_login_under_tls_sends_nothing() {
        let mut script = SmtpScript::implicit();
        script.extensions = &["8BITMIME"];
        let (server, road) = smtp_server(script);
        let port = server.port();
        let (errands, _) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((1, MailSecurity::Implicit), (port, MailSecurity::Implicit)),
            MailErrand::Send {
                record: frozen_send(1),
                sent_copy: None,
            },
        );
        assert_eq!(outcome.unwrap_err(), MailError::NoLoginOffered);
        let heard = heard_by(server);
        assert!(
            heard[0]
                .secured
                .iter()
                .all(|line| !line.starts_with("MAIL"))
        );
    }

    /// RED — **a refused SMTP login is an app password that no longer works**, and the
    /// server's echo of the SASL response is redacted.
    #[test]
    fn smtp_refused_password_is_named_and_its_echo_redacted() {
        use base64::Engine as _;
        let mut script = SmtpScript::implicit();
        let echoed =
            base64::engine::general_purpose::STANDARD.encode(format!("\0{LOGIN}\0{PASSWORD}"));
        script.refuse_login = Some(format!("Username and Password not accepted: {echoed}"));
        let (server, road) = smtp_server(script);
        let port = server.port();
        let (errands, lines) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on((1, MailSecurity::Implicit), (port, MailSecurity::Implicit)),
            MailErrand::Send {
                record: frozen_send(1),
                sent_copy: None,
            },
        );
        let error = outcome.unwrap_err();
        let MailError::PasswordRefused { server_said } = &error else {
            panic!("a refused password, not {error:?}");
        };
        assert!(
            server_said
                .redacted_text()
                .starts_with("535 5.7.8 Username and Password not accepted: <redacted>"),
            "{}",
            server_said.redacted_text()
        );
        holds_no_secret(server_said.redacted_text());
        holds_no_secret(&error.to_string());
        holds_no_secret(&format!("{error:?}"));
        assert_eq!(
            lines.lock().unwrap().as_slice(),
            ["mail: send at localhost: failed: password-refused"]
        );
        let heard = heard_by(server);
        assert!(
            heard[0]
                .secured
                .iter()
                .all(|line| !line.starts_with("MAIL"))
        );
    }

    /// RED — **a 4xx and a 5xx after the message, and a 5xx to `DATA`, are refusals with
    /// their codes**, never an accepted send, and no Sent copy is filed for any of them.
    #[test]
    fn smtp_data_refusals_keep_their_codes() {
        for (data_reply, message_reply, code) in [
            ("354 go ahead", "451 4.3.0 try again later", 451),
            ("354 go ahead", "554 5.7.1 rejected after the message", 554),
            ("554 5.7.1 no thanks", "250 unused", 554),
        ] {
            let mut script = SmtpScript::implicit();
            script.data_reply = data_reply;
            script.message_reply = message_reply;
            let (server, road) = smtp_server(script);
            let port = server.port();
            let (errands, _) = door_on(road);
            let outcome = run_errand(
                &errands,
                account_on((1, MailSecurity::Implicit), (port, MailSecurity::Implicit)),
                MailErrand::Send {
                    record: frozen_send(1),
                    sent_copy: Some("Sent".to_owned()),
                },
            );
            let Err(MailError::DataRefused { code: got, .. }) = outcome else {
                panic!("a refusal with its code, not {outcome:?}");
            };
            assert_eq!(got, code);
            drop(heard_by(server));
        }
    }

    /// RED — **a send runs only the record that was frozen for this account's generation**:
    /// a record frozen before the account's password changed (generation 1, the account now
    /// at 2) is refused before a connection is made.
    ///
    /// MUTATION (the brief's plant (a)): skip the record's check at the effect — the server
    /// hears `MAIL FROM` and the message goes out.
    #[test]
    fn smtp_refuses_a_record_frozen_for_another_generation() {
        let (server, road) = smtp_server(SmtpScript::implicit());
        let port = server.port();
        let (errands, _) = door_on(road);
        let mut account = account_on((1, MailSecurity::Implicit), (port, MailSecurity::Implicit));
        account.account.generation = 2;
        let outcome = run_errand(
            &errands,
            account,
            MailErrand::Send {
                record: frozen_send(1),
                sent_copy: None,
            },
        );
        assert_eq!(
            outcome.unwrap_err(),
            MailError::RecordMismatch {
                what: "the account it is sent from"
            }
        );
        let heard = heard_by(server);
        assert!(
            heard
                .iter()
                .all(|one| one.secured.iter().all(|line| !line.starts_with("MAIL"))),
            "the record's check comes before any byte: {heard:?}"
        );
    }

    /// RED — **a record frozen for another account, or from another sender, sends
    /// nothing**: each is refused at the effect, before a connection is made.
    ///
    /// MUTATION (the brief's plant (a)): skip the record's check at the effect — the server
    /// is reached and both go red.
    #[test]
    fn smtp_refuses_a_record_of_another_account_or_sender() {
        for (record, what) in [
            (
                frozen_send_as("another-account", 1, LOGIN),
                "the account it is sent from",
            ),
            (
                frozen_send_as("mail-test", 1, "someone.else@example.com"),
                "the sender",
            ),
        ] {
            let (server, road) = smtp_server(SmtpScript::implicit());
            let port = server.port();
            let (errands, _) = door_on(road);
            let outcome = run_errand(
                &errands,
                account_on((1, MailSecurity::Implicit), (port, MailSecurity::Implicit)),
                MailErrand::Send {
                    record,
                    sent_copy: None,
                },
            );
            assert_eq!(outcome.unwrap_err(), MailError::RecordMismatch { what });
            let heard = heard_by(server);
            assert!(heard.is_empty(), "no connection was made: {heard:?}");
        }
    }

    /// RED — **the worker logs in with the app password the store keeps under the account's
    /// key, and with none kept it reaches no server**: before a password is kept the errand
    /// fails as [`MailError::NoPassword`] and nothing connects; a password kept and then
    /// replaced logs in as the replacement.
    ///
    /// MUTATION: keep the pasted password under another key than the account's — the fetch
    /// finds none and this goes red.
    #[test]
    fn the_worker_logs_in_with_the_password_the_store_keeps() {
        use base64::Engine as _;
        let (server, road) = imap_server(ImapScript::implicit("IMAP4rev1 AUTH=PLAIN SASL-IR"));
        let port = server.port();
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&lines);
        let errands = door_noting(
            road,
            Arc::new(move |line: &str| kept.lock().unwrap().push(line.to_owned())),
        );
        let account = || account_on((port, MailSecurity::Implicit), (1, MailSecurity::Implicit));
        let outcome = run_errand(&errands, account(), MailErrand::Mailboxes);
        assert_eq!(outcome.unwrap_err(), MailError::NoPassword);
        keep_password(&errands, "first password");
        keep_password(&errands, PASSWORD);
        let listed = run_errand(&errands, account(), MailErrand::Mailboxes);
        assert!(
            matches!(&listed, Ok(MailAnswer::Mailboxes(found)) if found.len() == 2),
            "{listed:?}"
        );
        assert_eq!(
            lines.lock().unwrap().as_slice(),
            [
                "mail: mailboxes at localhost: failed: no-password",
                "mail: keep-password at the secret store: kept",
                "mail: keep-password at the secret store: kept",
                "mail: mailboxes at localhost: 2 mailboxes",
            ]
        );
        let heard = heard_by(server);
        assert_eq!(heard.len(), 1, "only the errand with a password connected");
        let plain =
            base64::engine::general_purpose::STANDARD.encode(format!("\0{LOGIN}\0{PASSWORD}"));
        assert!(
            heard[0]
                .secured
                .iter()
                .any(|line| line.contains(&format!("AUTHENTICATE PLAIN {plain}"))),
            "{:?}",
            heard[0].secured
        );
    }

    // ── the connect errand (0.5.0 T-05-CONNECTOR-ACCOUNTS) ──────────────────────────────

    /// Both servers on one identity, and the road that trusts it.
    fn both_servers(
        imap_script: ImapScript,
        smtp_script: SmtpScript,
    ) -> (Server<Heard>, Server<Heard>, MailRoad) {
        let identity = Arc::new(TestIdentity::for_host("localhost"));
        let road = MailRoad {
            trust: identity.trust(),
            timeouts: TlsTimeouts::STANDARD,
        };
        let smtp_identity = Arc::clone(&identity);
        let smtp =
            server_of(move |connection| serve_smtp(connection, &smtp_identity, &smtp_script));
        let imap = server_of(move |connection| serve_imap(connection, &identity, &imap_script));
        (imap, smtp, road)
    }

    /// RED — **the connect errand logs in to both servers and leaves**: IMAP's `LOGIN` then
    /// `LOGOUT`, SMTP's `AUTH` then `QUIT`, and nothing read or sent besides; the line says
    /// `connected`.
    ///
    /// MUTATION: skip the SMTP half — the SMTP server hears nothing and this goes red.
    #[test]
    fn the_connect_errand_logs_in_to_both_servers_and_leaves() {
        let (imap, smtp, road) = both_servers(
            ImapScript::implicit("IMAP4rev1 AUTH=PLAIN"),
            SmtpScript::implicit(),
        );
        let (errands, lines) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on(
                (imap.port(), MailSecurity::Implicit),
                (smtp.port(), MailSecurity::Implicit),
            ),
            MailErrand::Connect,
        );
        assert!(matches!(outcome, Ok(MailAnswer::Connected)), "{outcome:?}");
        let sent = heard_by(smtp);
        let secured = &sent[0].secured;
        assert!(secured[1].starts_with("AUTH PLAIN "), "{secured:?}");
        assert_eq!(secured.last().map(String::as_str), Some("QUIT"));
        // MUTATION: send `QUIT` with a bare line feed — a strict server waits for the `CRLF`
        // until the deadline, and this list names it.
        assert!(
            sent[0].bare.is_empty(),
            "every line ends in CRLF: {:?}",
            sent[0].bare
        );
        assert!(!secured.iter().any(|line| line.starts_with("MAIL FROM")));
        let read = heard_by(imap);
        let secured = &read[0].secured;
        assert!(
            secured
                .iter()
                .any(|line| line.contains(" LOGIN ") || line.contains(" AUTHENTICATE ")),
            "{secured:?}"
        );
        assert!(
            secured.last().is_some_and(|line| line.ends_with("LOGOUT")),
            "{secured:?}"
        );
        assert!(
            !secured
                .iter()
                .any(|line| line.contains("SELECT") || line.contains("FETCH"))
        );
        assert_eq!(
            *lines.lock().unwrap(),
            vec!["mail: connect at localhost: connected".to_owned()]
        );
    }

    /// RED — **a refused login is `Refused` and carries no server words to the page**: the
    /// IMAP server's own sentence is in neither the word nor the errand's line.
    ///
    /// MUTATION (plant c): give the outcome the error's `Display` — the server's words reach the
    /// page.
    #[test]
    fn a_refused_test_says_refused_and_no_server_words() {
        let imap_script = ImapScript {
            refuse_login: Some("[AUTHENTICATIONFAILED] ZQX-PROVIDER-TEXT".to_owned()),
            ..ImapScript::implicit("IMAP4rev1 AUTH=PLAIN")
        };
        let (imap, smtp, road) = both_servers(imap_script, SmtpScript::implicit());
        let (errands, lines) = door_on(road);
        let outcome = run_errand(
            &errands,
            account_on(
                (imap.port(), MailSecurity::Implicit),
                (smtp.port(), MailSecurity::Implicit),
            ),
            MailErrand::Connect,
        );
        let word = crate::connector_accounts::MailTestOutcome::of(&outcome);
        assert_eq!(
            word,
            crate::connector_accounts::MailTestOutcome::Refused,
            "{outcome:?}"
        );
        assert!(!word.text().contains("ZQX"));
        for line in lines.lock().unwrap().iter() {
            assert!(!line.contains("ZQX"), "{line}");
        }
        assert!(
            heard_by(smtp).is_empty(),
            "the test stops at the first refusal"
        );
        drop(imap);
    }

    /// RED — **the forget errand deletes the kept password and says whether one was there**:
    /// `true`, then `false` for the second, and the fetch after it finds none.
    ///
    /// MUTATION (plant b): answer the forget errand without deleting — the second says `true`.
    #[test]
    fn the_forget_errand_deletes_the_kept_password() {
        let (errands, lines) = door_on(MailRoad {
            trust: TlsTrust::System,
            timeouts: TlsTimeouts::STANDARD,
        });
        let account = || account_on((1, MailSecurity::Implicit), (1, MailSecurity::Implicit));
        for was in [true, false] {
            let outcome = run_errand(&errands, account(), MailErrand::ForgetPassword);
            assert!(
                matches!(outcome, Ok(MailAnswer::PasswordForgotten(answered)) if answered == was),
                "{outcome:?}"
            );
        }
        assert_eq!(
            *lines.lock().unwrap(),
            vec![
                "mail: forget-password at the secret store: deleted".to_owned(),
                "mail: forget-password at the secret store: none was kept".to_owned(),
            ]
        );
        let outcome = run_errand(&errands, account(), MailErrand::Connect);
        assert!(matches!(outcome, Err(MailError::NoPassword)), "{outcome:?}");
    }
}

/// The test account's credentials, the password [`PASSWORD`].
fn test_credentials() -> MailCredentials {
    let server = |port| MailServer {
        host: "localhost".to_owned(),
        port,
        security: MailSecurity::Implicit,
    };
    MailCredentials {
        account: MailAccountKey {
            id: "m1".to_owned(),
            generation: 1,
        },
        login: LOGIN.to_owned(),
        password: MailSecret::from_pasted(PASSWORD.to_owned()),
        imap: server(993),
        smtp: server(465),
    }
}

/// RED (Codex second pass of T-05-11b, P1) — **the redactor's copies of the password are
/// overwritten when it goes**: every needle (the password as it is, quoted, and in base64, alone
/// and in SASL `PLAIN`'s message) is a wiping owner, so a session that ends — on success or on an
/// error's way out, before connecting or after — leaves none of them in freed memory.
///
/// MUTATION: hold the needles as `String`s (as first built) — the drop overwrites nothing.
#[test]
fn the_redactors_copies_of_the_password_are_overwritten_when_it_goes() {
    let redactor = wire::Redactor::for_credentials(&test_credentials());
    let needles = redactor.needle_addresses();
    assert!(needles.len() >= 5, "{}", needles.len());
    let mark = crate::test_support::wipes_so_far();
    drop(redactor);
    for needle in needles {
        assert!(
            crate::test_support::wiped_since(mark, needle),
            "a needle went back unwiped"
        );
    }
}

/// RED (Codex second pass of T-05-11b, P1) — **a secret's buffer that grows overwrites the room
/// it leaves**, for bytes and for base64 alike: no ordinary copy is left where it was.
///
/// MUTATION: grow with `Vec::extend_from_slice` alone — the old allocation goes back unwiped.
#[test]
fn a_secret_buffer_that_grows_overwrites_the_room_it_leaves() {
    let mut bytes = wire::SecretBytes::with_room(4);
    bytes.append_secret(b"zqxw");
    let old = bytes.secret_bytes().as_ptr();
    let mark = crate::test_support::wipes_so_far();
    bytes.append_secret(b" plnt");
    assert!(crate::test_support::wiped_since(mark, old));
    assert_eq!(bytes.secret_bytes(), b"zqxw plnt");

    let mut encoded = wire::SecretBytes::with_room(2);
    encoded.append_secret(b"> ");
    let old = encoded.secret_bytes().as_ptr();
    let mark = crate::test_support::wipes_so_far();
    encoded.append_base64(PASSWORD.as_bytes());
    assert!(crate::test_support::wiped_since(mark, old));
    use base64::Engine as _;
    assert_eq!(
        encoded.secret_text(),
        format!(
            "> {}",
            base64::engine::general_purpose::STANDARD.encode(PASSWORD)
        )
    );
    let at = encoded.secret_bytes().as_ptr();
    let mark = crate::test_support::wipes_so_far();
    drop(encoded);
    assert!(crate::test_support::wiped_since(mark, at));
}

/// RED (Codex second pass of T-05-11b, P1) — **the lines a login sends are built at their
/// size**, in wiping owners: SASL `PLAIN`'s message and its base64 line never grow, so the only
/// copy of each is the one overwritten when it goes; and what they say is what SMTP's and IMAP's
/// logins send.
///
/// MUTATION: `format!` the line (as first built) — an ordinary `String` holds the password.
#[test]
fn the_lines_a_login_sends_are_built_at_their_size() {
    use base64::Engine as _;
    let engine = base64::engine::general_purpose::STANDARD;
    let plain = wire::sasl_plain(LOGIN.as_bytes(), PASSWORD.as_bytes());
    assert_eq!(plain.room(), plain.secret_bytes().len());
    assert_eq!(
        plain.secret_bytes(),
        format!("\0{LOGIN}\0{PASSWORD}").as_bytes()
    );
    let line = wire::base64_line(b"AUTH PLAIN ", plain.secret_bytes());
    assert_eq!(line.room(), line.secret_bytes().len());
    assert_eq!(
        line.secret_text(),
        format!(
            "AUTH PLAIN {}\r\n",
            engine.encode(format!("\0{LOGIN}\0{PASSWORD}"))
        )
    );
    let alone = wire::base64_secret(PASSWORD.as_bytes());
    assert_eq!(alone.room(), alone.secret_bytes().len());
    assert_eq!(alone.secret_text(), engine.encode(PASSWORD));
}
