//! `folio browser`'s grammar, and its one call against a fake Folio on a real tool endpoint in this
//! process (0.5.0 ticket 20): what each verb sends, what it prints for a person and with `--json`,
//! a refusal on standard error with its word, the environment's faults in `folio mcp`'s words — and
//! the credential in neither stream, the endpoint only in `open`'s answer on standard output.

use std::ffi::OsString;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use bt_platform::admission::WorkerCtx;
use bt_platform::tool_frame::{ToolFrame, ToolFrameKind, ToolHeard, ToolLinkFault};
use bt_platform::tool_pipe::{ToolLink, ToolPipe};
use serde_json::{Value, json};

use super::*;
use crate::cli::{BrowserAsk, BrowserCall, BrowserUsage, browser};
use crate::mcp_server::environment_of;

/// The credential every present environment here is given: it must never be seen again.
const SECRET: &str = "cred-browser-0123456789-never-said";

/// The bound the fake Folio's endpoint is retired within.
const RETIRE_BOUND: Duration = Duration::from_secs(10);

fn words(line: &[&str]) -> Vec<OsString> {
    line.iter().map(OsString::from).collect()
}

/// **The grammar**: three verbs, `--json` once anywhere, `close` with exactly one pane; anything
/// else is the usage line; another first word is not this verb at all.
#[test]
fn the_verb_takes_open_list_and_close_with_one_pane() {
    let call = |line: &[&str]| browser(words(line));
    let asked = |ask: BrowserAsk, json: bool| Some(Ok(BrowserCall { ask, json }));
    assert_eq!(call(&["browser", "open"]), asked(BrowserAsk::Open, false));
    assert_eq!(
        call(&["browser", "open", "--json"]),
        asked(BrowserAsk::Open, true)
    );
    assert_eq!(call(&["browser", "list"]), asked(BrowserAsk::List, false));
    assert_eq!(
        call(&["browser", "--json", "close", "ab12"]),
        asked(BrowserAsk::Close("ab12".to_owned()), true)
    );
    for refused in [
        &["browser"][..],
        &["browser", "open", "x"],
        &["browser", "open", "--json", "--json"],
        &["browser", "close"],
        &["browser", "close", "a", "b"],
        &["browser", "close", "--opener"],
        &["browser", "open", "--opener", "x"],
        &["browser", "launch"],
    ] {
        assert_eq!(call(refused), Some(Err(BrowserUsage)), "{refused:?}");
    }
    assert_eq!(call(&["attention", "x:y"]), None);
    assert_eq!(call(&[]), None);
}

/// **A thread of the thread door's**, so its body holds the worker's context the link takes.
fn on_a_worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> T {
    bt_platform::spawn_at_priority("browser-test", bt_platform::ThreadPriority::Normal, body)
        .expect("the test's worker starts")
        .join()
        .expect("the test's worker")
}

/// The product's connect.
struct Connect;

impl ToolsWorld for Connect {
    fn connect(
        &self,
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
    ) -> Result<ToolLink, ToolLinkFault> {
        ToolLink::connect(worker, endpoint, hello)
    }
}

/// **A fake Folio**: it welcomes one hello carrying the credential, hears one call, and answers it
/// with `result`; the call it heard comes back to the test.
struct FakeFolio {
    pipe: ToolPipe,
    heard: Receiver<Value>,
}

impl FakeFolio {
    fn start(ctx: &WorkerCtx, tag: &str, result: Value) -> Self {
        let directory = bt_testpath::temp_path(&format!("bt-app-browser-{tag}"));
        std::fs::create_dir_all(&directory).expect("the scratch directory is made");
        let (to_test, heard) = channel();
        let to_test = Mutex::new(Some(to_test));
        let pipe = ToolPipe::start(ctx, &directory, move |link| {
            let Some(to_test) = to_test
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take()
            else {
                return;
            };
            let result = result.clone();
            bt_platform::spawn_at_priority(
                "browser-fake-folio",
                bt_platform::ThreadPriority::Normal,
                move |ctx| {
                    let frame = |link: &ToolLink| match link.receive(ctx) {
                        Ok(ToolHeard::Frame(frame)) => frame,
                        other => panic!("a whole frame, not {other:?}"),
                    };
                    let hello = frame(&link);
                    assert_eq!(hello.kind, ToolFrameKind::Hello);
                    let said: Value = serde_json::from_slice(&hello.body).expect("JSON");
                    assert_eq!(said, json!({"wire": 1, "credential": SECRET}));
                    link.send(ctx, &ToolFrame::new(ToolFrameKind::Welcome, 0, Vec::new()))
                        .expect("welcomed");
                    let call = frame(&link);
                    assert_eq!(call.kind, ToolFrameKind::Call);
                    let body = json!({ "result": result }).to_string().into_bytes();
                    link.send(
                        ctx,
                        &ToolFrame::new(ToolFrameKind::Answered, call.request, body),
                    )
                    .expect("answered");
                    let _ = to_test.send(serde_json::from_slice(&call.body).expect("JSON"));
                },
            )
            .expect("the fake Folio's reader starts");
        })
        .expect("the fake Folio's endpoint opens");
        Self { pipe, heard }
    }
}

/// A tool result whose one text block is `line`.
fn result_of(line: &Value, is_error: bool) -> Value {
    json!({"content": [{"type": "text", "text": line.to_string()}], "isError": is_error})
}

/// **One run of the verb** against a fake Folio answering `result`: the call Folio heard, the exit
/// code, standard output and standard error.
fn run(tag: &'static str, call: BrowserCall, result: Value) -> (Value, i32, String, String) {
    on_a_worker(move |ctx| {
        let folio = FakeFolio::start(ctx, tag, result);
        let environment = environment_of(Some(SECRET.into()), Some(folio.pipe.name().into()));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = ask_folio(ctx, environment, &call, &Connect, &mut out, &mut err);
        let heard = folio.heard.recv().expect("Folio heard the call");
        assert!(folio.pipe.retire_within(ctx, RETIRE_BOUND));
        let (out, err) = (
            String::from_utf8(out).expect("text"),
            String::from_utf8(err).expect("text"),
        );
        assert!(
            !out.contains(SECRET) && !err.contains(SECRET),
            "the credential is said"
        );
        (heard, code, out, err)
    })
}

const ENDPOINT: &str = "http://127.0.0.1:50123";
const PANE: &str = "000000000000000000000000000b0001";

fn opened() -> Value {
    json!({"folio_browser": 1, "pane": PANE, "endpoint": ENDPOINT,
           "note": bt_workbench::tool_face::BROWSER_ENDPOINT_NOTE})
}

/// **`open` sends `browser_open` with no arguments**, and prints the pane, its endpoint and the
/// sentence, one to a line, on standard output alone.
#[test]
fn open_prints_the_pane_its_endpoint_and_the_sentence() {
    let call = BrowserCall {
        ask: BrowserAsk::Open,
        json: false,
    };
    let (heard, code, out, err) = run("open", call, result_of(&opened(), false));
    assert_eq!(heard, json!({"name": "browser_open", "arguments": {}}));
    assert_eq!(code, 0);
    assert_eq!(
        out,
        format!(
            "{PANE}\n{ENDPOINT}\n{}\n",
            bt_workbench::tool_face::BROWSER_ENDPOINT_NOTE
        )
    );
    assert_eq!(err, "", "nothing on standard error");
}

/// **`--json` prints Folio's object on one line**, as it said it.
#[test]
fn open_with_json_prints_folios_object() {
    let call = BrowserCall {
        ask: BrowserAsk::Open,
        json: true,
    };
    let (_, code, out, _) = run("json", call, result_of(&opened(), false));
    assert_eq!(code, 0);
    assert_eq!(out, format!("{}\n", opened()));
}

/// **A refusal is one line on standard error**, its word and its sentence, exit 1, and nothing on
/// standard output.
#[test]
fn a_refusal_is_said_on_standard_error_with_its_word() {
    let refused = json!({"folio_status": 1, "outcome": "not_executed", "reason": "blank_cap",
                         "detail": "4 of 4 Blank browsers are open; close one of your browser panes."});
    let call = BrowserCall {
        ask: BrowserAsk::Open,
        json: true,
    };
    let (_, code, out, err) = run("refused", call, result_of(&refused, true));
    assert_eq!(code, 1);
    assert_eq!(out, "");
    assert_eq!(
        err,
        "blank_cap: 4 of 4 Blank browsers are open; close one of your browser panes.\n"
    );
}

/// **`list` and `close`** send their tool and their pane, and print a line per pane — its id, its
/// kind, its endpoint where it is the caller's — and the pane closed.
#[test]
fn list_and_close_send_their_tool_and_print_their_panes() {
    let listed = json!({"folio_browser": 1, "panes": [
        {"pane": PANE, "profile": "blank", "endpoint": ENDPOINT},
        {"pane": "00000000000000000000000000000002", "profile": "folio"}]});
    let call = BrowserCall {
        ask: BrowserAsk::List,
        json: false,
    };
    let (heard, code, out, _) = run("list", call, result_of(&listed, false));
    assert_eq!(heard, json!({"name": "browser_list", "arguments": {}}));
    assert_eq!(code, 0);
    assert_eq!(
        out,
        format!("{PANE} blank {ENDPOINT}\n00000000000000000000000000000002 folio\n")
    );
    let call = BrowserCall {
        ask: BrowserAsk::Close(PANE.to_owned()),
        json: false,
    };
    let closed = json!({"folio_browser": 1, "closed": PANE});
    let (heard, code, out, _) = run("close", call, result_of(&closed, false));
    assert_eq!(
        heard,
        json!({"name": "browser_close", "arguments": {"pane": PANE}})
    );
    assert_eq!(code, 0);
    assert_eq!(out, format!("{PANE}\n"));
}

/// A world in which nothing listens at any endpoint.
struct Nobody;

impl ToolsWorld for Nobody {
    fn connect(
        &self,
        _worker: &WorkerCtx,
        _endpoint: &str,
        _hello: &[u8],
    ) -> Result<ToolLink, ToolLinkFault> {
        Err(ToolLinkFault::Absent)
    }
}

/// **Outside a pane, a variable missing, Folio not running**: `folio mcp`'s sentence on standard
/// error, exit 1, and the endpoint's name in no line.
#[test]
fn the_environments_faults_are_said_in_folio_mcps_words() {
    let call = BrowserCall {
        ask: BrowserAsk::Open,
        json: false,
    };
    let endpoint = "folio-tool-nobody-listens";
    for (environment, said) in [
        (
            environment_of(None, None),
            ToolsFault::OutsidePane.sentence(),
        ),
        (
            environment_of(Some(SECRET.into()), None),
            ToolsFault::VariableMissing(crate::tool_credential::TOOL_PIPE_VARIABLE).sentence(),
        ),
        (
            environment_of(Some(SECRET.into()), Some(endpoint.into())),
            ToolsFault::FolioNotRunning.sentence(),
        ),
    ] {
        let call = call.clone();
        let (code, out, err) = on_a_worker(move |ctx| {
            let (mut out, mut err) = (Vec::new(), Vec::new());
            let code = ask_folio(ctx, environment, &call, &Nobody, &mut out, &mut err);
            (code, out, err)
        });
        let err = String::from_utf8(err).expect("text");
        assert_eq!(code, 1);
        assert!(out.is_empty());
        assert_eq!(err, format!("{said}\n"));
        assert!(!err.contains(SECRET) && !err.contains(endpoint), "{err}");
    }
}

/// The usage line is constant: it says back nothing it was given.
#[test]
fn the_usage_line_is_constant() {
    assert_eq!(USAGE_LINE.matches('\n').count(), 1);
    assert!(USAGE_LINE.ends_with('\n'));
}
