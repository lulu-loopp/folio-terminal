//! Settings ▸ Connectors' accounts (0.5.0 T-05-CONNECTOR-ACCOUNTS): the four words, the form,
//! the answers adopted into the records, and the add and remove flows through the real mail door
//! over a throwaway secret store (`SecretStore::throwaway`, a keychain of the test's own on macOS,
//! never the person's). The flows that reach a server are in `mail_connector_tests.rs`, beside its
//! scripted servers.

use std::sync::mpsc;

use bt_platform::secret_store::SecretStore;
use bt_platform::tls::{TlsPhase, TlsTimeouts, TlsTrust};

use super::*;
use crate::mail_connector::{MailNote, MailRoad, ServerWords};

/// The app password every test here pastes: spaced the way a provider shows one, and marked so a
/// leak of it is found by a plain search.
const PASSWORD: &str = "zqxw plnt pass word";

/// The four words Test may say.
fn the_four_words() -> [&'static str; 4] {
    [
        MailTestOutcome::Connected.text(),
        MailTestOutcome::Refused.text(),
        MailTestOutcome::NoTls.text(),
        MailTestOutcome::Unreachable.text(),
    ]
}

/// A form for `example.com`, every field filled.
fn full_form(has_password: bool) -> MailForm<'static> {
    MailForm {
        name: "Work",
        address: "someone@example.com",
        login: "",
        incoming: "imap.example.com:993",
        incoming_security: MailSecurityV1::Implicit,
        outgoing: "smtp.example.com:587",
        outgoing_security: MailSecurityV1::StartTls,
        has_password,
    }
}

/// **A door of the test's own**: the mail door over a throwaway store in a scratch folder, its
/// diagnostics lines and its wakes kept for the test.
struct TestConnectors {
    door: ConnectorDoor,
    lines: Arc<Mutex<Vec<String>>>,
    woken: mpsc::Receiver<()>,
    _folder: crate::test_support::ScratchFolder,
}

impl TestConnectors {
    fn new() -> Self {
        let folder = crate::test_support::ScratchFolder::create(
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/tb-tests")
                .join(bt_testpath::unique_name("connector-secrets")),
        );
        let lines = Arc::new(Mutex::new(Vec::new()));
        let kept = Arc::clone(&lines);
        let note: MailNote = Arc::new(move |line: &str| kept.lock().unwrap().push(line.to_owned()));
        let errands = MailErrands::on_road(
            MailRoad {
                trust: TlsTrust::System,
                timeouts: TlsTimeouts::STANDARD,
            },
            SecretStore::throwaway(&folder),
            note,
        );
        let (wake, woken) = mpsc::channel();
        let wake = Mutex::new(wake);
        Self {
            door: ConnectorDoor::new(errands, move || {
                let _ = wake.lock().unwrap().send(());
            }),
            lines,
            woken,
            _folder: folder,
        }
    }

    /// The next answer, after its wake.
    fn next_answer(&self) -> ConnectorAnswer {
        self.woken.recv().expect("the worker wakes the window");
        let mut answers = self.door.take_answers();
        assert_eq!(answers.len(), 1, "one answer per wake: {answers:?}");
        answers.remove(0)
    }

    /// **Whether a password is kept for `record`**, asked of the door's own store under the key
    /// the door fetches by: the delete answers whether one was there, so the question is asked
    /// last, or the answer kept again after it.
    fn forget_answers_one_was_kept(&self, record: &MailAccountV1) -> bool {
        let (sent, answered) = mpsc::channel();
        self.door
            .errands
            .begin_mail_errand(
                mail_account_of(record).expect("a record this page wrote"),
                MailErrand::ForgetPassword,
                move |outcome| {
                    let _ = sent.send(outcome);
                },
            )
            .expect("the door starts the errand");
        match answered.recv().expect("the worker answers") {
            Ok(MailAnswer::PasswordForgotten(was)) => was,
            other => panic!("the store answered {other:?}"),
        }
    }
}

/// RED — **every way an errand can end is one of the four words**, and each word is one of the
/// four strings the page has: a server's words never reach it.
///
/// MUTATION: map `PasswordRefused` to `Connected` — the refusal reads as a connection.
#[test]
fn every_way_an_errand_ends_is_one_of_the_four_words() {
    let words = ServerWords::planted("Invalid credentials ZQX-PROVIDER-TEXT");
    let cases = [
        (Ok(MailAnswer::Connected), MailTestOutcome::Connected),
        (
            Err(MailError::PasswordRefused {
                server_said: words.clone(),
            }),
            MailTestOutcome::Refused,
        ),
        (
            Err(MailError::Refused {
                step: "the login",
                server_said: words,
            }),
            MailTestOutcome::Refused,
        ),
        (Err(MailError::NoLoginOffered), MailTestOutcome::Refused),
        (Err(MailError::NoPassword), MailTestOutcome::Refused),
        (
            Err(MailError::Garbled {
                step: "the greeting",
                what: "x",
            }),
            MailTestOutcome::Refused,
        ),
        (
            Err(MailError::NoTls {
                host: "imap.example.com".to_owned(),
            }),
            MailTestOutcome::NoTls,
        ),
        (
            Err(MailError::Tls(TlsError::CertificateRefused {
                reason: "x".to_owned(),
            })),
            MailTestOutcome::NoTls,
        ),
        (
            Err(MailError::Tls(TlsError::Handshake {
                reason: "x".to_owned(),
            })),
            MailTestOutcome::NoTls,
        ),
        (
            Err(MailError::Tls(TlsError::Unresolved {
                host: "imap.example.com".to_owned(),
                reason: "x".to_owned(),
            })),
            MailTestOutcome::Unreachable,
        ),
        (
            Err(MailError::Tls(TlsError::Unreachable {
                host: "imap.example.com".to_owned(),
                port: 993,
                reason: "x".to_owned(),
            })),
            MailTestOutcome::Unreachable,
        ),
        (
            Err(MailError::Tls(TlsError::TimedOut(TlsPhase::Connect))),
            MailTestOutcome::Unreachable,
        ),
        (
            Err(MailError::Cut { step: "the login" }),
            MailTestOutcome::Unreachable,
        ),
    ];
    for (outcome, word) in cases {
        assert_eq!(MailTestOutcome::of(&outcome), word, "{outcome:?}");
        let text = MailTestOutcome::of(&outcome).text();
        assert!(the_four_words().contains(&text), "{text}");
        assert!(!text.contains("ZQX"), "{text}");
    }
}

/// RED — **the form makes a record with nothing secret in it**: the address and the two servers
/// are required, a server is `host:port`, the name and the login fall back to the address, and the
/// first field that refuses is the one named.
#[test]
fn the_form_makes_a_record_with_nothing_secret_in_it() {
    let record = draft_record(&full_form(true), 7).expect("a whole form");
    assert_eq!(record.id, "m7");
    assert_eq!(record.generation, 1);
    assert_eq!(record.name, "Work");
    assert_eq!(record.login, "someone@example.com", "the login falls back");
    assert_eq!(
        record.imap,
        MailServerV1 {
            host: "imap.example.com".to_owned(),
            port: 993,
            security: MailSecurityV1::Implicit,
        }
    );
    assert_eq!(record.smtp.port, 587);
    assert_eq!(record.smtp.security, MailSecurityV1::StartTls);

    let unnamed = MailForm {
        name: " ",
        ..full_form(true)
    };
    assert_eq!(
        draft_record(&unnamed, 1).unwrap().name,
        "someone@example.com"
    );
    let bracketed = MailForm {
        incoming: "[::1]:143",
        ..full_form(true)
    };
    assert_eq!(draft_record(&bracketed, 1).unwrap().imap.host, "::1");

    for (form, refusal) in [
        (
            MailForm {
                address: "",
                ..full_form(true)
            },
            DraftRefusal::Missing(MailField::Address),
        ),
        (
            MailForm {
                incoming: "",
                ..full_form(true)
            },
            DraftRefusal::Missing(MailField::Incoming),
        ),
        (
            MailForm {
                incoming: "imap.example.com",
                ..full_form(true)
            },
            DraftRefusal::NotHostAndPort(MailField::Incoming),
        ),
        (
            MailForm {
                outgoing: "smtp.example.com:0",
                ..full_form(true)
            },
            DraftRefusal::NotHostAndPort(MailField::Outgoing),
        ),
        (
            MailForm {
                outgoing: "smtp example.com:465",
                ..full_form(true)
            },
            DraftRefusal::NotHostAndPort(MailField::Outgoing),
        ),
        (full_form(false), DraftRefusal::Missing(MailField::Password)),
    ] {
        assert_eq!(draft_record(&form, 1), Err(refusal));
    }
}

/// A record for the answers below.
fn record(id: &str) -> MailAccountV1 {
    MailAccountV1 {
        id: id.to_owned(),
        ..draft_record(&full_form(true), 1).unwrap()
    }
}

/// RED — **a record is written only after its password is kept, and goes only after its password
/// is gone**: `NotKept` writes nothing, `Kept` appends and marks its number handed out,
/// `NotRemoved` keeps the record and says so, `Removed` takes it; a test's word lands only on the
/// generation it ran on and only while the row is waiting for it.
///
/// MUTATION: remove the record on `NotRemoved` — the record goes while its secret may be kept.
#[test]
fn a_record_follows_its_secret_in_and_out() {
    let mut connectors = ConnectorsV1::default();
    let mut rows = ConnectorRows {
        keeping: true,
        ..ConnectorRows::default()
    };
    let adopted = adopt_connector_answer(&mut connectors, &mut rows, ConnectorAnswer::NotKept);
    assert_eq!(adopted, Adopted::default());
    assert!(connectors.mail.is_empty());
    assert!(!rows.keeping && rows.keep_refused);

    rows.keeping = true;
    let adopted = adopt_connector_answer(
        &mut connectors,
        &mut rows,
        ConnectorAnswer::Kept(record("m3")),
    );
    assert_eq!(
        adopted,
        Adopted {
            records_changed: true,
            added: true,
            asked_by: None,
        }
    );
    assert_eq!(connectors.mail.len(), 1);
    assert_eq!(connectors.minted, 3);
    assert_eq!(next_account_number(&connectors), 4);
    assert!(!rows.keeping && !rows.keep_refused);

    rows.notes.insert("m3".to_owned(), AccountNote::Removing);
    let adopted = adopt_connector_answer(
        &mut connectors,
        &mut rows,
        ConnectorAnswer::NotRemoved {
            id: "m3".to_owned(),
        },
    );
    assert_eq!(adopted, Adopted::default());
    assert_eq!(connectors.mail.len(), 1, "the record stays");
    assert_eq!(rows.notes["m3"], AccountNote::NotRemoved);
    assert_eq!(
        AccountNote::NotRemoved.text(),
        Text::MailNoteNotRemoved.text()
    );

    rows.notes.insert("m3".to_owned(), AccountNote::Testing);
    for (generation, landed) in [(2, false), (1, true)] {
        adopt_connector_answer(
            &mut connectors,
            &mut rows,
            ConnectorAnswer::Tested {
                id: "m3".to_owned(),
                generation,
                outcome: MailTestOutcome::NoTls,
            },
        );
        assert_eq!(
            rows.notes["m3"] == AccountNote::Tested(MailTestOutcome::NoTls),
            landed,
            "generation {generation}"
        );
    }

    let adopted = adopt_connector_answer(
        &mut connectors,
        &mut rows,
        ConnectorAnswer::Removed {
            id: "m3".to_owned(),
        },
    );
    assert!(adopted.records_changed);
    assert!(connectors.mail.is_empty());
    assert!(rows.notes.is_empty());
    assert_eq!(connectors.minted, 3, "a number is never handed out again");
}

/// RED — **Add keeps the pasted password under the key the door fetches by, and nothing of it
/// reaches the record, `settings.json` or a log line.** The record comes back only after the
/// store answered.
///
/// MUTATION (plant a): write the password into the record's login, or into the errand's line —
/// the record's JSON or the lines carry it.
#[test]
fn add_keeps_the_password_in_the_store_and_nowhere_else() {
    let connectors = TestConnectors::new();
    let mut settings = bt_persist::SettingsV1::default();
    let number = next_account_number(&settings.connectors);
    let added = draft_record(&full_form(true), number).unwrap();
    connectors
        .door
        .begin_keep(added.clone(), MailSecret::from_pasted(PASSWORD.to_owned()))
        .expect("the door starts the errand");
    let answer = connectors.next_answer();
    assert!(
        matches!(&answer, ConnectorAnswer::Kept(kept) if *kept == added),
        "{answer:?}"
    );
    let mut rows = ConnectorRows {
        keeping: true,
        ..ConnectorRows::default()
    };
    let adopted = adopt_connector_answer(&mut settings.connectors, &mut rows, answer);
    assert!(adopted.added);

    let written = serde_json::to_string_pretty(&settings).expect("settings serialise");
    assert!(written.contains("\"connectors\""), "{written}");
    assert!(written.contains("imap.example.com"), "{written}");
    assert!(
        !written.contains(PASSWORD),
        "the password is in settings.json"
    );
    let lines = connectors.lines.lock().unwrap().clone();
    assert_eq!(
        lines,
        vec!["mail: keep-password at the secret store: kept".to_owned()]
    );
    for line in &lines {
        assert!(!line.contains(PASSWORD), "{line}");
    }
    assert!(
        connectors.forget_answers_one_was_kept(&settings.connectors.mail[0]),
        "the password is kept under the key the door fetches by"
    );
}

/// RED — **Remove deletes the secret before the record goes**: the answer that lets the record
/// go comes after the store's delete, and nothing is kept under the account's key after it.
///
/// MUTATION (plant b): run any errand but the delete for Remove — the password stays behind.
#[test]
fn remove_deletes_the_secret_before_the_record_goes() {
    let connectors = TestConnectors::new();
    let mut settings = bt_persist::SettingsV1::default();
    let added = draft_record(&full_form(true), 1).unwrap();
    connectors
        .door
        .begin_keep(added, MailSecret::from_pasted(PASSWORD.to_owned()))
        .unwrap();
    let mut rows = ConnectorRows::default();
    adopt_connector_answer(
        &mut settings.connectors,
        &mut rows,
        connectors.next_answer(),
    );
    let kept = settings.connectors.mail[0].clone();

    connectors.door.begin_remove(&kept).unwrap();
    let answer = connectors.next_answer();
    assert!(
        matches!(&answer, ConnectorAnswer::Removed { id } if *id == kept.id),
        "{answer:?}"
    );
    adopt_connector_answer(&mut settings.connectors, &mut rows, answer);
    assert!(settings.connectors.mail.is_empty());
    assert!(
        !connectors.forget_answers_one_was_kept(&kept),
        "the password was left behind"
    );
    let lines = connectors.lines.lock().unwrap().clone();
    assert_eq!(
        lines[1], "mail: forget-password at the secret store: deleted",
        "{lines:?}"
    );
}

/// RED — **Test against a server nobody runs says Unreachable**, one of the four words, through
/// the door's own connect errand.
#[test]
fn test_against_no_server_says_unreachable() {
    let connectors = TestConnectors::new();
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        listener.local_addr().unwrap().port()
    };
    let mut added = draft_record(&full_form(true), 1).unwrap();
    added.imap.host = "127.0.0.1".to_owned();
    added.imap.port = port;
    connectors
        .door
        .begin_keep(added.clone(), MailSecret::from_pasted(PASSWORD.to_owned()))
        .unwrap();
    let _ = connectors.next_answer();
    connectors.door.begin_test(&added).unwrap();
    let answer = connectors.next_answer();
    assert!(
        matches!(
            answer,
            ConnectorAnswer::Tested {
                outcome: MailTestOutcome::Unreachable,
                generation: 1,
                ..
            }
        ),
        "{answer:?}"
    );
}
