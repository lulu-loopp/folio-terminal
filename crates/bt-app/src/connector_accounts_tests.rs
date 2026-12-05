//! Settings ▸ Connectors' accounts (0.5.0 T-05-CONNECTOR-ACCOUNTS): the four words, the form,
//! the answers adopted into the records, and the add and remove flows through the real mail door
//! over a throwaway secret store (`SecretStore::throwaway`, a keychain of the test's own on macOS,
//! never the person's). The flows that reach a server are in `mail_connector_tests.rs`, beside its
//! scripted servers.

use std::sync::mpsc;

use bt_platform::secret_store::SecretStore;
use bt_platform::tls::{TlsPhase, TlsTimeouts, TlsTrust};

use super::*;
use crate::mail_connector::{ERRANDS_CEILING, MailNote, MailRoad, ServerWords};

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
    /// Closed, an errand's worker waits in its diagnostics line, which comes before its place at
    /// the door is given back: what holds the door's workers out ([`Self::hold_the_workers`]).
    gate: Arc<(Mutex<bool>, std::sync::Condvar)>,
    /// One message per worker that has reached the gate.
    at_the_gate: Mutex<mpsc::Receiver<()>>,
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
        let gate = Arc::new((Mutex::new(true), std::sync::Condvar::new()));
        let (arrived, at_the_gate) = mpsc::channel();
        let arrived = Mutex::new(arrived);
        let gate_of_note = Arc::clone(&gate);
        let note: MailNote = Arc::new(move |line: &str| {
            kept.lock().unwrap().push(line.to_owned());
            let (open, turned) = &*gate_of_note;
            let mut open = open.lock().unwrap();
            if !*open {
                let _ = arrived.lock().unwrap().send(());
                while !*open {
                    open = turned.wait(open).unwrap();
                }
            }
        });
        // The calendar door's store is a throwaway of its own beside the mail one's, and its
        // fetch answers from no network: these tests settle records, they fetch no feed.
        let calendars = CalendarErrands::over(
            Arc::new(|_place| Err(bt_platform::http::HttpsRefusal::Status(404))),
            SecretStore::throwaway(&folder.join("calendar")),
            Arc::clone(&note),
        );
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
            door: ConnectorDoor::new(errands, calendars, move || {
                let _ = wake.lock().unwrap().send(());
            }),
            lines,
            woken,
            gate,
            at_the_gate: Mutex::new(at_the_gate),
            _folder: folder,
        }
    }

    /// **Every place at the door taken**: [`ERRANDS_CEILING`] errands of the test's own, each
    /// worker held at the closed gate; their outcomes come back on the receiver once
    /// [`Self::let_the_workers_go`] opens it.
    fn hold_the_workers(&self, record: &MailAccountV1) -> mpsc::Receiver<()> {
        *self.gate.0.lock().unwrap() = false;
        let (ended, outcomes) = mpsc::channel();
        for _ in 0..ERRANDS_CEILING {
            let ended = ended.clone();
            self.door
                .errands
                .begin_mail_errand(
                    mail_account_of(record).expect("a record this page wrote"),
                    MailErrand::HasPassword,
                    move |_| {
                        let _ = ended.send(());
                    },
                )
                .expect("under the ceiling");
        }
        let at_the_gate = self.at_the_gate.lock().unwrap();
        for _ in 0..ERRANDS_CEILING {
            at_the_gate.recv().expect("each worker reaches the gate");
        }
        outcomes
    }

    /// The gate opened, and every held errand back.
    fn let_the_workers_go(&self, outcomes: &mpsc::Receiver<()>) {
        *self.gate.0.lock().unwrap() = true;
        self.gate.1.notify_all();
        for _ in 0..ERRANDS_CEILING {
            outcomes.recv().expect("each held errand ends");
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
/// are required, the address is a mail address and a server `host:port` with a DNS name or an IP
/// address (Codex review of T-05-11b, P2), the name and the login fall back to the address, the
/// record starts `Keeping`, and the first field that refuses is the one named.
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
        (
            MailForm {
                address: "not-an-address",
                ..full_form(true)
            },
            DraftRefusal::NotAnAddress(MailField::Address),
        ),
        (
            MailForm {
                incoming: "/:993",
                ..full_form(true)
            },
            DraftRefusal::NotHostAndPort(MailField::Incoming),
        ),
        (
            MailForm {
                outgoing: "smtp_mail.example.com:465",
                ..full_form(true)
            },
            DraftRefusal::NotHostAndPort(MailField::Outgoing),
        ),
        (full_form(false), DraftRefusal::Missing(MailField::Password)),
    ] {
        assert_eq!(draft_record(&form, 1), Err(refusal));
    }
}

/// A record for the answers below, its password kept.
fn record(id: &str) -> MailAccountV1 {
    MailAccountV1 {
        id: id.to_owned(),
        state: MailAccountStateV1::Kept,
        ..draft_record(&full_form(true), 1).unwrap()
    }
}

/// The window whose form asks in the tests below.
fn asking_window() -> winit::window::WindowId {
    winit::window::WindowId::from(1_u64)
}

/// The state the records give `id`.
fn state_of(connectors: &ConnectorsV1, id: &str) -> Option<MailAccountStateV1> {
    state_on_disk(connectors, id)
}

impl TestConnectors {
    /// **Keep `PASSWORD` for `record` in the door's store**, as an add that finished did.
    fn keep_for(&self, record: &MailAccountV1) {
        self.door
            .begin_keep(record, MailSecret::from_pasted(PASSWORD.to_owned()))
            .expect("the door starts the errand");
        assert!(
            matches!(self.next_answer(), ConnectorAnswer::Kept { .. }),
            "the store keeps it"
        );
    }

    /// **One turn of the page's** over `connectors`, the file holding `on_disk`: every answer the
    /// workers queue adopted until none is out, then the accounts moved on.
    fn settle(
        &self,
        connectors: &mut ConnectorsV1,
        on_disk: &ConnectorsV1,
        write_refused: bool,
        rows: &mut ConnectorRows,
    ) -> Moved {
        let mut moved = advance_connectors(connectors, on_disk, write_refused, rows, &self.door);
        while rows.notes.values().any(|note| note.is_out())
            || rows
                .add
                .as_ref()
                .is_some_and(|add| matches!(add.stage, AddStage::Keeping))
        {
            self.woken.recv().expect("the worker wakes the window");
            for answer in self.door.take_answers() {
                let one = adopt_connector_answer(connectors, rows, answer);
                moved.records_changed |= one.records_changed;
                moved.form_done = moved.form_done.or(one.form_done);
            }
        }
        moved
    }
}

/// RED (Codex review of T-05-11b, P1) — **an add keeps the password only once the file holds its
/// record, and closes the form only once the file holds it as kept**: the record is stored
/// `Keeping` with nothing kept; a turn before the write lands keeps nothing; the write landed,
/// the password is kept and the record says `Kept`; the form closes only when the file says so.
/// Nothing of the password reaches the record, `settings.json` or a log line.
///
/// MUTATION (plant a): write the password into the record's login, or into the errand's line —
/// the record's JSON or the lines carry it. MUTATION: begin the keep at the press — the store
/// holds a password the file names no account for.
#[test]
fn an_add_keeps_the_password_only_once_the_file_holds_its_record() {
    let connectors = TestConnectors::new();
    let mut settings = bt_persist::SettingsV1::default();
    let mut rows = ConnectorRows::default();
    let number = settings.connectors.next_number().unwrap();
    let added = draft_record(&full_form(true), number).unwrap();
    assert_eq!(added.state, MailAccountStateV1::Keeping);
    rows.begin_add(
        &mut settings.connectors,
        added.clone(),
        MailSecret::from_pasted(PASSWORD.to_owned()),
        asking_window(),
    );
    assert_eq!(settings.connectors.minted, 1);
    assert!(rows.add_is_out());

    // The write is on its way: nothing is kept yet.
    let empty = ConnectorsV1::default();
    let moved = connectors.settle(&mut settings.connectors, &empty, false, &mut rows);
    assert_eq!(moved, Moved::default());
    assert!(
        connectors.lines.lock().unwrap().is_empty(),
        "nothing was kept"
    );

    // The file holds the record as `Keeping`: the password is kept, the record says `Kept`.
    let on_disk = settings.connectors.clone();
    let moved = connectors.settle(&mut settings.connectors, &on_disk, false, &mut rows);
    assert!(
        moved.records_changed && moved.form_done.is_none(),
        "{moved:?}"
    );
    assert_eq!(
        state_of(&settings.connectors, "m1"),
        Some(MailAccountStateV1::Kept)
    );
    assert!(rows.add_is_out(), "the form waits for the file");

    // The file holds `Kept`: the form that asked is done.
    let on_disk = settings.connectors.clone();
    let moved = connectors.settle(&mut settings.connectors, &on_disk, false, &mut rows);
    assert_eq!(moved.form_done, Some(asking_window()));
    assert!(!rows.add_is_out() && rows.add_refused().is_none());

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

/// RED (Codex review of T-05-11b, P1) — **a refused write of the record ends the add before the
/// password is kept**: the record and the password go, the form says settings could not be
/// saved, and the store holds nothing.
///
/// MUTATION: keep the password on a refused write — the store holds a password for an account
/// the file never named.
#[test]
fn a_refused_write_ends_the_add_before_anything_is_kept() {
    let connectors = TestConnectors::new();
    let mut settings = bt_persist::SettingsV1::default();
    let mut rows = ConnectorRows::default();
    let added = draft_record(&full_form(true), 1).unwrap();
    rows.begin_add(
        &mut settings.connectors,
        added.clone(),
        MailSecret::from_pasted(PASSWORD.to_owned()),
        asking_window(),
    );
    let moved = connectors.settle(
        &mut settings.connectors,
        &ConnectorsV1::default(),
        true,
        &mut rows,
    );
    assert!(
        moved.records_changed && moved.form_done.is_none(),
        "{moved:?}"
    );
    assert!(settings.connectors.mail.is_empty());
    assert_eq!(rows.add_refused(), Some(AddRefusal::NotWritten));
    assert_eq!(
        AddRefusal::NotWritten.text(),
        Text::MailAddNotWritten.text()
    );
    assert!(!rows.add_is_out());
    assert_eq!(settings.connectors.minted, 1, "the number stays handed out");
    assert!(
        !connectors.forget_answers_one_was_kept(&added),
        "a password was kept for an account the file never named"
    );
}

/// RED (Codex review of T-05-11b, P1) — **a start that finds an add unfinished asks the store**:
/// interrupted before the password was kept, the record becomes `NotKept` and its row says to add
/// it again; interrupted after, it becomes `Kept`. Each is asked once a run.
///
/// MUTATION: settle a pending record as `Kept` without asking — an account whose password was
/// never kept reads as ready.
#[test]
fn a_start_settles_an_unfinished_add_by_asking_the_store() {
    let connectors = TestConnectors::new();
    let mut before = record("m1");
    before.state = MailAccountStateV1::Keeping;
    let mut after = record("m2");
    after.state = MailAccountStateV1::Keeping;
    connectors.keep_for(&after);
    let mut file = ConnectorsV1 {
        mail: vec![before, after],
        calendar: Vec::new(),
        minted: 2,
    };
    let on_disk = file.clone();
    let mut rows = ConnectorRows::default();
    assert_eq!(
        rows.line_of(&file.mail[0]),
        (Some(Text::MailNoteAdding.text()), true)
    );
    let moved = connectors.settle(&mut file, &on_disk, false, &mut rows);
    assert!(moved.records_changed);
    assert_eq!(state_of(&file, "m1"), Some(MailAccountStateV1::NotKept));
    assert_eq!(state_of(&file, "m2"), Some(MailAccountStateV1::Kept));
    assert_eq!(
        rows.line_of(&file.mail[0]),
        (Some(Text::MailNoteNotKept.text()), false)
    );
    assert_eq!(rows.line_of(&file.mail[1]), (None, false));
    let lines = connectors.lines.lock().unwrap().clone();
    assert!(
        lines.contains(&"mail: has-password at the secret store: none is kept".to_owned())
            && lines.contains(&"mail: has-password at the secret store: one is kept".to_owned()),
        "{lines:?}"
    );

    // A record still `Keeping` after its answer (the file not yet written) is not asked again.
    let mut again = on_disk.clone();
    let moved = connectors.settle(&mut again, &on_disk, false, &mut rows);
    assert_eq!(moved, Moved::default());
}

/// RED (Codex review of T-05-11b, P1) — **a removal deletes the password only once the file holds
/// the record as `Removing`, and the record goes only after the delete**: a turn before the write
/// lands deletes nothing; a refused write puts the record back as the file holds it and its row
/// says so; a start that finds a record `Removing` deletes again, whether the password is still
/// there or already gone.
///
/// MUTATION (plant b): run any errand but the delete for Remove — the password stays behind.
/// MUTATION: delete at the press — the file names an account as kept whose password is gone.
#[test]
fn a_removal_deletes_the_password_only_once_the_file_holds_it() {
    let connectors = TestConnectors::new();
    let kept = record("m3");
    connectors.keep_for(&kept);
    let mut settings = ConnectorsV1 {
        mail: vec![kept.clone()],
        calendar: Vec::new(),
        minted: 3,
    };
    let mut rows = ConnectorRows::default();
    let file_before = settings.clone();
    assert!(rows.press_remove(&mut settings, "m3"));
    assert_eq!(
        state_of(&settings, "m3"),
        Some(MailAccountStateV1::Removing)
    );
    assert_eq!(
        rows.line_of(&settings.mail[0]),
        (Some(Text::MailNoteRemoving.text()), true)
    );

    // The write is on its way: nothing is deleted.
    let moved = connectors.settle(&mut settings, &file_before, false, &mut rows);
    assert_eq!(moved, Moved::default());
    // The write was refused: the record is put back, and its row says the removal was refused.
    let moved = connectors.settle(&mut settings, &file_before, true, &mut rows);
    assert!(moved.records_changed);
    assert_eq!(state_of(&settings, "m3"), Some(MailAccountStateV1::Kept));
    assert_eq!(rows.notes["m3"], AccountNote::NotRemoved);
    assert!(
        connectors.lines.lock().unwrap().len() == 1,
        "nothing was deleted"
    );

    // Pressed again, and the file holds `Removing`: the password goes, then the record.
    assert!(rows.press_remove(&mut settings, "m3"));
    let on_disk = settings.clone();
    let moved = connectors.settle(&mut settings, &on_disk, false, &mut rows);
    assert!(moved.records_changed);
    assert!(settings.mail.is_empty());
    assert!(rows.notes.is_empty());
    assert_eq!(settings.minted, 3, "a number is never handed out again");
    assert!(
        !connectors.forget_answers_one_was_kept(&kept),
        "the password was left behind"
    );

    // A start that finds the record still `Removing` (the record's removal never landed) deletes
    // again — nothing is there now — and the record goes.
    let mut removing = kept.clone();
    removing.state = MailAccountStateV1::Removing;
    let mut file = ConnectorsV1 {
        mail: vec![removing],
        calendar: Vec::new(),
        minted: 3,
    };
    let on_disk = file.clone();
    let moved = connectors.settle(&mut file, &on_disk, false, &mut ConnectorRows::default());
    assert!(moved.records_changed && file.mail.is_empty(), "{file:?}");
    let lines = connectors.lines.lock().unwrap().clone();
    assert!(
        lines.contains(&"mail: forget-password at the secret store: deleted".to_owned())
            && lines
                .contains(&"mail: forget-password at the secret store: none was kept".to_owned()),
        "{lines:?}"
    );
}

/// RED — **every answer moves the records and the rows as it says**: `NotKept` drops the add's
/// record and says why; `NotRemoved` keeps the record `Removing`, says so, and leaves the store to
/// be asked, whose `PasswordThere` makes it `Kept` again; a test's word lands only on the
/// generation it ran on and only while the row is waiting for it.
///
/// MUTATION: remove the record on `NotRemoved` — the record goes while its secret may be kept.
/// MUTATION: make the record `Kept` on `NotRemoved` (as first built) — an account the store
/// holds no password for reads as kept.
#[test]
fn a_record_follows_its_secret_in_and_out() {
    let mut connectors = ConnectorsV1::default();
    let mut rows = ConnectorRows::default();
    rows.begin_add(
        &mut connectors,
        draft_record(&full_form(true), 1).unwrap(),
        MailSecret::from_pasted(PASSWORD.to_owned()),
        asking_window(),
    );
    rows.add.as_mut().unwrap().stage = AddStage::Keeping;
    let moved = adopt_connector_answer(
        &mut connectors,
        &mut rows,
        ConnectorAnswer::NotKept {
            id: "m1".to_owned(),
        },
    );
    assert!(moved.records_changed);
    assert!(connectors.mail.is_empty());
    assert!(!rows.add_is_out());
    assert_eq!(rows.add_refused(), Some(AddRefusal::NotKept));

    connectors.mail.push(record("m3"));
    rows.notes.insert("m3".to_owned(), AccountNote::Removing);
    connectors.mail[0].state = MailAccountStateV1::Removing;
    let moved = adopt_connector_answer(
        &mut connectors,
        &mut rows,
        ConnectorAnswer::NotRemoved {
            id: "m3".to_owned(),
        },
    );
    assert_eq!(connectors.mail.len(), 1, "the record stays");
    assert_eq!(
        connectors.mail[0].state,
        MailAccountStateV1::Removing,
        "a refused delete says nothing of what the store holds"
    );
    assert!(!moved.records_changed);
    assert_eq!(rows.notes["m3"], AccountNote::NotRemoved);
    assert!(rows.unconfirmed.contains("m3"), "the store is to be asked");
    // The store's word settles it: the password is there, so the account is kept again.
    let moved = adopt_connector_answer(
        &mut connectors,
        &mut rows,
        ConnectorAnswer::PasswordThere {
            id: "m3".to_owned(),
            there: true,
        },
    );
    assert!(moved.records_changed);
    assert_eq!(connectors.mail[0].state, MailAccountStateV1::Kept);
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
}

/// RED (Codex review of T-05-11b, P1) — **an errand whose worker panicked leaves the record
/// pending for the next start**: the worker contains the panic and answers `Panicked`, which is
/// `Lost` whatever the errand was; the add ends with its form saying it did not finish, the
/// record keeps `Keeping`, and this run does not ask about it again.
///
/// MUTATION: hand `Panicked` to the errand's own answer — a keep that panicked reads `NotKept`
/// and its record goes while its password may be kept.
#[test]
fn an_errand_whose_worker_panicked_leaves_the_record_pending() {
    let kept = |outcome: Result<MailAnswer, MailError>| match outcome {
        Ok(_) => ConnectorAnswer::Kept {
            id: "m1".to_owned(),
        },
        Err(_) => ConnectorAnswer::NotKept {
            id: "m1".to_owned(),
        },
    };
    assert!(matches!(
        settled("m1".to_owned(), Err(MailError::Panicked), kept),
        ConnectorAnswer::Lost { id } if id == "m1"
    ));
    assert!(matches!(
        settled("m1".to_owned(), Err(MailError::NoPassword), kept),
        ConnectorAnswer::NotKept { .. }
    ));
    assert!(matches!(
        settled("m1".to_owned(), Ok(MailAnswer::PasswordKept), kept),
        ConnectorAnswer::Kept { .. }
    ));
    assert_eq!(
        MailTestOutcome::of(&Err(MailError::Panicked)),
        MailTestOutcome::Refused
    );
    assert!(
        crate::contained_panic::contain(|| -> u8 { panic!("scripted: a mail worker's fault") })
            .is_err(),
        "the worker's boundary answers a panic"
    );

    let mut connectors = ConnectorsV1::default();
    let mut rows = ConnectorRows::default();
    rows.begin_add(
        &mut connectors,
        draft_record(&full_form(true), 1).unwrap(),
        MailSecret::from_pasted(PASSWORD.to_owned()),
        asking_window(),
    );
    rows.add.as_mut().unwrap().stage = AddStage::Keeping;
    let moved = adopt_connector_answer(
        &mut connectors,
        &mut rows,
        ConnectorAnswer::Lost {
            id: "m1".to_owned(),
        },
    );
    assert!(!moved.records_changed);
    assert_eq!(
        state_of(&connectors, "m1"),
        Some(MailAccountStateV1::Keeping)
    );
    assert!(!rows.add_is_out());
    assert_eq!(rows.add_refused(), Some(AddRefusal::Unfinished));
    assert_eq!(
        rows.line_of(&connectors.mail[0]),
        (Some(Text::MailNoteUnfinished.text()), false)
    );
    let doors = TestConnectors::new();
    let on_disk = connectors.clone();
    let moved = advance_connectors(&mut connectors, &on_disk, false, &mut rows, &doors.door);
    assert_eq!(moved, Moved::default(), "this run does not ask again");
    assert!(doors.lines.lock().unwrap().is_empty());
}

/// RED — **Test runs only on an account whose password is kept**, and against a server nobody
/// runs says Unreachable, one of the four words, through the door's own connect errand.
#[test]
fn test_against_no_server_says_unreachable() {
    let connectors = TestConnectors::new();
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback listener");
        listener.local_addr().unwrap().port()
    };
    let mut added = record("m1");
    added.imap.host = "127.0.0.1".to_owned();
    added.imap.port = port;
    connectors.keep_for(&added);
    let mut rows = ConnectorRows::default();
    let mut pending = added.clone();
    pending.state = MailAccountStateV1::NotKept;
    rows.press_test(&connectors.door, &pending);
    assert!(
        rows.notes.is_empty(),
        "no test of an account with no password kept"
    );
    rows.press_test(&connectors.door, &added);
    assert_eq!(rows.notes["m1"], AccountNote::Testing);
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

/// RED (Codex second pass of T-05-11b, P1) — **a delete the door did not begin leaves the record
/// `Removing`, and the next turn begins it**: an account whose password was never kept
/// (`NotKept`) is removed while every place at the door is taken; the refusal to start is not the
/// store's word, so the record does not come back `Kept` — it stays `Removing`, its row says the
/// removal did not go, and once the workers are free the next turn deletes (nothing is there) and
/// the record goes.
///
/// MUTATION: restore `Kept` when `begin_remove` is refused (as first built) — an account with no
/// password reads as kept.
#[test]
fn a_removal_the_door_did_not_begin_stays_removing_until_it_is_begun() {
    let connectors = TestConnectors::new();
    let mut not_kept = record("m4");
    not_kept.state = MailAccountStateV1::NotKept;
    let mut settings = ConnectorsV1 {
        mail: vec![not_kept.clone()],
        calendar: Vec::new(),
        minted: 4,
    };
    let mut rows = ConnectorRows::default();
    assert!(rows.press_remove(&mut settings, "m4"));
    let on_disk = settings.clone();

    let held = connectors.hold_the_workers(&not_kept);
    let moved = advance_connectors(&mut settings, &on_disk, false, &mut rows, &connectors.door);
    assert!(!moved.records_changed, "{settings:?}");
    assert_eq!(
        state_of(&settings, "m4"),
        Some(MailAccountStateV1::Removing),
        "a delete not begun says nothing of the store"
    );
    assert_eq!(rows.notes["m4"], AccountNote::NotRemoved);
    assert_eq!(
        rows.line_of(&settings.mail[0]),
        (Some(Text::MailNoteNotRemoved.text()), false)
    );
    connectors.let_the_workers_go(&held);

    let moved = connectors.settle(&mut settings, &on_disk, false, &mut rows);
    assert!(
        moved.records_changed && settings.mail.is_empty(),
        "{settings:?}"
    );
    assert!(rows.notes.is_empty());
    assert!(
        connectors
            .lines
            .lock()
            .unwrap()
            .contains(&"mail: forget-password at the secret store: none was kept".to_owned())
    );
}

/// RED (Codex second pass of T-05-11b, P1) — **a delete the store refused leaves the record
/// `Removing` until the store has said whether the password is there**: a start that finds a
/// record `Removing` (the password already deleted, the record's removal never landed) has its
/// retried delete refused; the record stays `Removing`, the next turn asks the store, and the
/// store holding nothing ends the removal — the record goes. The same refusal over a password
/// the store still holds puts the record back `Kept`, on the store's word.
///
/// MUTATION: restore `Kept` on `NotRemoved` (as first built) — the record reads as kept with no
/// password behind it. MUTATION: delete again instead of asking — a store that refuses every
/// delete is asked to delete at every turn.
#[test]
fn a_removal_the_store_refused_is_settled_by_asking_the_store() {
    let connectors = TestConnectors::new();
    let mut removing = record("m5");
    removing.state = MailAccountStateV1::Removing;
    let mut file = ConnectorsV1 {
        mail: vec![removing],
        calendar: Vec::new(),
        minted: 6,
    };
    let on_disk = file.clone();
    let mut rows = ConnectorRows::default();
    // The start's delete, refused by the store.
    let moved = adopt_connector_answer(
        &mut file,
        &mut rows,
        ConnectorAnswer::NotRemoved {
            id: "m5".to_owned(),
        },
    );
    assert!(!moved.records_changed);
    assert_eq!(state_of(&file, "m5"), Some(MailAccountStateV1::Removing));

    let moved = connectors.settle(&mut file, &on_disk, false, &mut rows);
    assert!(moved.records_changed && file.mail.is_empty(), "{file:?}");
    assert!(rows.notes.is_empty());
    let lines = connectors.lines.lock().unwrap().clone();
    assert_eq!(
        lines,
        vec!["mail: has-password at the secret store: none is kept".to_owned()],
        "the store was asked, and nothing was deleted again"
    );

    // The password is still kept: the record is kept again, and its row says the removal did
    // not go.
    let kept = record("m6");
    connectors.keep_for(&kept);
    let mut removing = kept.clone();
    removing.state = MailAccountStateV1::Removing;
    let mut file = ConnectorsV1 {
        mail: vec![removing],
        calendar: Vec::new(),
        minted: 6,
    };
    let on_disk = file.clone();
    let mut rows = ConnectorRows::default();
    adopt_connector_answer(
        &mut file,
        &mut rows,
        ConnectorAnswer::NotRemoved {
            id: "m6".to_owned(),
        },
    );
    let moved = connectors.settle(&mut file, &on_disk, false, &mut rows);
    assert!(moved.records_changed);
    assert_eq!(state_of(&file, "m6"), Some(MailAccountStateV1::Kept));
    assert_eq!(rows.notes["m6"], AccountNote::NotRemoved);
    assert!(connectors.forget_answers_one_was_kept(&kept));
}
