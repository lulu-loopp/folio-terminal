//! A Blank browser's endpoint, as text (0.5.0 ticket 6, contract C4): the port
//! file, the `/json/version` check, when a result may be told, the download rule
//! of Folio's own connection, and the small JSON reader under them.

use super::*;

const BROWSER: &str = "/devtools/browser/4f6c9a1e-0b7d-4c5e-9a3b-2d1e0f9c8b7a";

fn file() -> PortFile {
    PortFile {
        port: 9333,
        browser_path: BROWSER.to_owned(),
    }
}

// ── The port file ───────────────────────────────────────────────────────────

#[test]
fn the_port_file_is_under_the_folders_ebwebview() {
    let folder = Path::new("profile");
    assert_eq!(
        devtools_port_file(folder),
        folder.join("EBWebView").join("DevToolsActivePort")
    );
}

#[test]
fn a_port_file_reads_its_port_and_browser_path() {
    assert_eq!(PortFile::parse(&format!("9333\n{BROWSER}")), Ok(file()));
    assert_eq!(
        PortFile::parse(&format!("9333\r\n{BROWSER}\r\n")),
        Ok(file())
    );
}

#[test]
fn a_malformed_port_file_is_no_endpoint() {
    for text in [
        String::new(),
        "9333".to_owned(),
        format!("0\n{BROWSER}"),
        format!("65536\n{BROWSER}"),
        format!("123456\n{BROWSER}"),
        format!("-1\n{BROWSER}"),
        "9333\n/devtools/page/abc".to_owned(),
        "9333\n/devtools/browser/".to_owned(),
        "9333\n/devtools/browser/../../x".to_owned(),
        format!("9333\n{BROWSER}\nthird"),
        format!("9333\n{BROWSER}{}", " ".repeat(PORT_FILE_CEILING)),
    ] {
        assert!(
            PortFile::parse(&text).is_err(),
            "{text:?} was read as a port file"
        );
    }
}

// ── The check ───────────────────────────────────────────────────────────────

fn answer(url: &str) -> String {
    format!(r#"{{"Browser":"Edg/131.0","Protocol-Version":"1.3","webSocketDebuggerUrl":"{url}"}}"#)
}

#[test]
fn the_version_answer_names_the_files_browser_on_loopback() {
    assert_eq!(
        version_answer_matches(&answer(&format!("ws://127.0.0.1:9333{BROWSER}")), &file()),
        Ok(())
    );
    assert_eq!(
        version_answer_matches(&answer(&format!("ws://localhost:9333{BROWSER}")), &file()),
        Ok(())
    );
}

/// A stale file whose port another browser now holds, a different browser on the
/// same port, a non-loopback address, an answer that is not JSON: no endpoint.
#[test]
fn a_stale_or_foreign_answer_is_refused() {
    for body in [
        answer(&format!("ws://127.0.0.1:9334{BROWSER}")),
        answer("ws://127.0.0.1:9333/devtools/browser/another"),
        answer(&format!("ws://10.0.0.5:9333{BROWSER}")),
        answer(&format!("wss://127.0.0.1:9333{BROWSER}")),
        r#"{"Browser":"Edg/131.0"}"#.to_owned(),
        "<html>".to_owned(),
        format!("{}{}", answer(""), " ".repeat(VERSION_ANSWER_CEILING)),
    ] {
        assert!(
            version_answer_matches(&body, &file()).is_err(),
            "{body:?} was taken for the file's browser"
        );
    }
}

/// RED (ticket 20, P5) — **a refusal of the version answer repeats nothing of it**: its words
/// go into a pane's `NoEndpoint` and the trace line, so they never name the answer's port or its
/// browser's path.
///
/// MUTATION: `format!("the answer names another port: {url}")` — the port reaches the line.
#[test]
fn no_refusal_of_the_version_answer_names_its_port() {
    let file = PortFile {
        port: 47_123,
        browser_path: BROWSER.to_owned(),
    };
    for body in [
        answer(&format!("ws://127.0.0.1:47124{BROWSER}")),
        answer("ws://127.0.0.1:47123/devtools/browser/another"),
        answer(&format!("ws://10.0.0.5:47123{BROWSER}")),
        answer(&format!("wss://127.0.0.1:47123{BROWSER}")),
        answer("ws://127.0.0.1:47123"),
        answer(&format!("ws://127.0.0.1{BROWSER}")),
    ] {
        let why = version_answer_matches(&body, &file).expect_err("refused");
        assert!(
            !why.contains("4712") && !why.contains("devtools"),
            "{why:?} repeats the answer"
        );
    }
}

// ── When it may be told ─────────────────────────────────────────────────────

fn claim() -> EndpointClaim {
    EndpointClaim {
        profile: BrowserProfile::Blank("b".into()),
        entry: 3,
        lifetime: 7,
        browser: ProcessIdentity {
            pid: 20,
            created: 2000,
        },
    }
}

fn now() -> EndpointNow {
    EndpointNow {
        entry: Some(3),
        lifetime: Some(7),
        browser: Some(ProcessIdentity {
            pid: 20,
            created: 2000,
        }),
        controller_live: true,
        closing: false,
        downloads_inside: true,
    }
}

/// Codex finding 5: a result is told only for the claim it was made for.
#[test]
fn an_endpoint_is_told_only_while_its_claim_is_current() {
    assert!(claim().still_current(&now()));
    let stale = [
        EndpointNow {
            entry: Some(4),
            ..now()
        },
        EndpointNow {
            lifetime: Some(8),
            ..now()
        },
        EndpointNow {
            lifetime: None,
            ..now()
        },
        EndpointNow {
            browser: Some(ProcessIdentity {
                pid: 20,
                created: 3000,
            }),
            ..now()
        },
        EndpointNow {
            controller_live: false,
            ..now()
        },
        EndpointNow {
            closing: true,
            ..now()
        },
        // Ticket 20: the browser's downloads not yet kept inside its own folder.
        EndpointNow {
            downloads_inside: false,
            ..now()
        },
    ];
    for now in stale {
        assert!(
            !claim().still_current(&now),
            "{now:?} published a stale result"
        );
    }
}

#[test]
fn the_endpoint_is_loopback_on_its_port() {
    let endpoint = DebuggingEndpoint::on_port(9333);
    assert_eq!(endpoint.port(), 9333);
    assert_eq!(endpoint.http_url(), "http://127.0.0.1:9333");
}

// ── Folio's own connection ──────────────────────────────────────────────────

#[test]
fn the_connection_opens_with_the_default_behaviour_and_events() {
    let open = JsonValue::parse(&CdpSession::open_message()).expect("JSON");
    assert_eq!(
        open.field("method").and_then(JsonValue::as_str),
        Some("Browser.setDownloadBehavior")
    );
    let params = open.field("params").expect("params");
    assert_eq!(
        params.field("behavior").and_then(JsonValue::as_str),
        Some("default"),
        "never allow or allowAndName: either switches the handler off (S-8)"
    );
    assert_eq!(params.field("eventsEnabled"), Some(&JsonValue::Bool(true)));
}

#[test]
fn the_endpoint_waits_for_the_opening_to_be_answered() {
    let mut session = CdpSession::new();
    assert!(!session.is_open());
    assert_eq!(
        session.on_message(r#"{"id":1,"result":{}}"#),
        Ok(vec![CdpAction::Opened])
    );
    assert!(session.is_open());
    let mut refused = CdpSession::new();
    let actions = refused
        .on_message(r#"{"id":1,"error":{"code":-32000,"message":"no"}}"#)
        .expect("JSON");
    assert!(matches!(actions.as_slice(), [CdpAction::OpenRefused(_)]));
    assert!(!refused.is_open());
}

/// The commands `actions` sends, read back: method, id and params.
fn sent(actions: &[CdpAction]) -> Vec<(String, u64, JsonValue)> {
    actions
        .iter()
        .filter_map(|action| match action {
            CdpAction::Send(text) => Some(JsonValue::parse(text).expect("JSON")),
            _ => None,
        })
        .map(|command| {
            (
                command
                    .field("method")
                    .and_then(JsonValue::as_str)
                    .expect("a method")
                    .to_owned(),
                command
                    .field("id")
                    .and_then(JsonValue::as_u64)
                    .expect("an id"),
                command.field("params").cloned().expect("params"),
            )
        })
        .collect()
}

fn will_begin(guid: &str) -> String {
    format!(
        r#"{{"method":"Browser.downloadWillBegin","params":{{"frameId":"F","guid":"{guid}","url":"https://example.test/a.exe","suggestedFilename":"a.exe"}}}}"#
    )
}

/// The context a cancel is sent to, `None` for the default one.
fn context_of(params: &JsonValue) -> Option<&str> {
    params.field("browserContextId").and_then(JsonValue::as_str)
}

/// Rule A (BMI revision (m)): **every download Folio's connection is told of is
/// cancelled by its guid**, whoever set the behaviour since — in the default
/// context at once, with the browser's contexts asked for at the same moment.
#[test]
fn every_download_it_is_told_of_is_cancelled() {
    let mut session = CdpSession::new();
    let actions = session.on_message(&will_begin("g-1")).expect("JSON");
    let commands = sent(&actions);
    let [(cancel, cancel_id, params), (contexts, _, _)] = commands.as_slice() else {
        panic!("a cancel and the contexts' question: {actions:?}");
    };
    assert_eq!(cancel, "Browser.cancelDownload");
    assert_eq!(
        params.field("guid").and_then(JsonValue::as_str),
        Some("g-1")
    );
    assert_eq!(context_of(params), None, "the default context first");
    assert_eq!(contexts, "Target.getBrowserContexts");
    let second = sent(&session.on_message(&will_begin("g-2")).expect("JSON"));
    assert!(
        second.iter().all(|(_, id, _)| id != cancel_id),
        "each command has an id of its own"
    );
    // The default context accepts it: cancelled, and said.
    assert_eq!(
        session.on_message(&format!(r#"{{"id":{cancel_id},"result":{{}}}}"#)),
        Ok(vec![CdpAction::Download(BlankDownload::Cancelled {
            guid: "g-1".to_owned()
        })])
    );
}

/// RED (plant 5) — Codex review of the branch, item 1: **a download in a context an
/// agent made (`newContext`) is cancelled in that context.** The default context's
/// manager answers "No download item found"; the browser's list of contexts
/// brings a cancel naming each, and the one that holds the download accepts.
#[test]
fn a_download_in_another_browser_context_is_cancelled_in_that_context() {
    let mut session = CdpSession::new();
    let first = sent(&session.on_message(&will_begin("g")).expect("JSON"));
    let [(_, default_id, _), (_, contexts_id, _)] = first.as_slice() else {
        panic!("{first:?}");
    };
    assert_eq!(
        session.on_message(&format!(
            r#"{{"id":{default_id},"error":{{"code":-32602,"message":"No download item found for the given GUID"}}}}"#
        )),
        Ok(Vec::new()),
        "one refusal is not the end while the contexts are still to come"
    );
    let actions = session
        .on_message(&format!(
            r#"{{"id":{contexts_id},"result":{{"browserContextIds":["C-agent","C-other"]}}}}"#
        ))
        .expect("JSON");
    let cancels = sent(&actions);
    assert_eq!(
        cancels
            .iter()
            .map(|(method, _, params)| (method.as_str(), context_of(params)))
            .collect::<Vec<_>>(),
        vec![
            ("Browser.cancelDownload", Some("C-agent")),
            ("Browser.cancelDownload", Some("C-other")),
        ],
        "a cancel in every context the browser listed"
    );
    assert_eq!(
        session.on_message(&format!(
            r#"{{"id":{},"error":{{"code":-32602,"message":"No download item found for the given GUID"}}}}"#,
            cancels[1].1
        )),
        Ok(Vec::new())
    );
    assert_eq!(
        session.on_message(&format!(r#"{{"id":{},"result":{{}}}}"#, cancels[0].1)),
        Ok(vec![CdpAction::Download(BlankDownload::Cancelled {
            guid: "g".to_owned()
        })])
    );
}

/// Codex review of the branch, item 1: **a download no context cancels is said,
/// not dropped** — the rule no longer holds, and the keeper closes the browser on
/// it. The same when the browser will not list its contexts.
#[test]
fn a_download_no_context_cancels_is_said() {
    let refusal =
        r#""error":{"code":-32602,"message":"No download item found for the given GUID"}"#;
    let mut session = CdpSession::new();
    let first = sent(&session.on_message(&will_begin("g")).expect("JSON"));
    let (default_id, contexts_id) = (first[0].1, first[1].1);
    let listed = session
        .on_message(&format!(
            r#"{{"id":{contexts_id},"result":{{"browserContextIds":["C"]}}}}"#
        ))
        .expect("JSON");
    let context_id = sent(&listed)[0].1;
    assert_eq!(
        session.on_message(&format!(r#"{{"id":{default_id},{refusal}}}"#)),
        Ok(Vec::new())
    );
    let actions = session
        .on_message(&format!(r#"{{"id":{context_id},{refusal}}}"#))
        .expect("JSON");
    let [CdpAction::Download(BlankDownload::NotCancelled { guid, why })] = actions.as_slice()
    else {
        panic!("{actions:?}");
    };
    assert_eq!(guid, "g");
    assert!(why.contains("No download item found"), "{why}");

    let mut unlisted = CdpSession::new();
    let first = sent(&unlisted.on_message(&will_begin("h")).expect("JSON"));
    assert_eq!(
        unlisted.on_message(&format!(r#"{{"id":{},{refusal}}}"#, first[0].1)),
        Ok(Vec::new())
    );
    let actions = unlisted
        .on_message(&format!(
            r#"{{"id":{},"error":{{"code":-32601,"message":"not allowed"}}}}"#,
            first[1].1
        ))
        .expect("JSON");
    assert!(
        matches!(
            actions.as_slice(),
            [CdpAction::Download(BlankDownload::NotCancelled { .. })]
        ),
        "{actions:?}"
    );
}

#[test]
fn a_download_that_completed_before_its_cancel_is_removed() {
    let mut session = CdpSession::new();
    assert_eq!(
        session.on_message(
            r#"{"method":"Browser.downloadProgress","params":{"guid":"g","state":"completed","filePath":"C:\\Users\\x\\Downloads\\a.exe"}}"#
        ),
        Ok(vec![CdpAction::RemoveCompleted {
            guid: "g".to_owned(),
            path: PathBuf::from(r"C:\Users\x\Downloads\a.exe")
        }])
    );
    for quiet in [
        r#"{"method":"Browser.downloadProgress","params":{"guid":"g","state":"canceled"}}"#,
        r#"{"method":"Browser.downloadProgress","params":{"guid":"g","state":"inProgress","filePath":"x"}}"#,
        r#"{"method":"Target.targetCreated","params":{}}"#,
        r#"{"id":5,"result":{}}"#,
    ] {
        assert_eq!(session.on_message(quiet), Ok(Vec::new()), "{quiet}");
    }
}

/// Codex review of the branch, item 9: **a completed download whose file the
/// browser does not name is said** — `filePath` is optional in the protocol, and
/// a file Folio cannot find is one it cannot delete.
#[test]
fn a_completed_download_without_its_file_is_said() {
    for completed in [
        r#"{"method":"Browser.downloadProgress","params":{"guid":"g","state":"completed","filePath":""}}"#,
        r#"{"method":"Browser.downloadProgress","params":{"guid":"g","state":"completed"}}"#,
    ] {
        let actions = CdpSession::new().on_message(completed).expect("JSON");
        assert!(
            matches!(
                actions.as_slice(),
                [CdpAction::Download(BlankDownload::Landed {
                    path: None,
                    deleted: Err(_),
                    ..
                })]
            ),
            "{completed}: {actions:?}"
        );
    }
}

#[test]
fn an_unreadable_message_is_an_error_and_not_a_silence() {
    assert!(CdpSession::new().on_message("not json").is_err());
}

#[test]
fn browser_close_ends_the_whole_browser() {
    let mut session = CdpSession::new();
    let close = JsonValue::parse(&session.close_message()).expect("JSON");
    assert_eq!(
        close.field("method").and_then(JsonValue::as_str),
        Some("Browser.close")
    );
}

// ── The JSON reader ─────────────────────────────────────────────────────────

#[test]
fn json_reads_what_a_protocol_message_holds() {
    let value = JsonValue::parse(
        r#" {"a": [1, -2.5e3, true, false, null], "b": "x\"\\\/\b\f\n\r\tA\u00e9\ud83d\ude00", "c": {}} "#,
    )
    .expect("JSON");
    assert_eq!(
        value.field("b").and_then(JsonValue::as_str),
        Some("x\"\\/\u{8}\u{c}\n\r\tA\u{e9}\u{1f600}")
    );
    let JsonValue::Array(items) = value.field("a").expect("a") else {
        panic!("not an array");
    };
    assert_eq!(items.len(), 5);
    assert_eq!(items[0].as_u64(), Some(1));
    assert_eq!(items[1].as_u64(), None);
    assert_eq!(value.field("c"), Some(&JsonValue::Object(Vec::new())));
    let again = JsonValue::parse(&value.to_string()).expect("its own output is JSON");
    assert_eq!(again, value);
}

#[test]
fn json_refuses_what_is_not_json_and_what_is_too_deep() {
    for text in [
        "",
        "{",
        r#"{"a":}"#,
        r#"{"a":1,}"#,
        "[1 2]",
        "01",
        r#""\x""#,
        r#""\ud83d""#,
        "tru",
        "{} {}",
    ] {
        assert!(JsonValue::parse(text).is_err(), "{text:?} was read as JSON");
    }
    let deep = format!(
        "{}{}",
        "[".repeat(JSON_DEPTH + 1),
        "]".repeat(JSON_DEPTH + 1)
    );
    assert!(JsonValue::parse(&deep).is_err(), "no depth bound");
    let deep_enough = format!("{}{}", "[".repeat(JSON_DEPTH), "]".repeat(JSON_DEPTH));
    assert!(JsonValue::parse(&deep_enough).is_ok());
}
