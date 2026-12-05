//! **The tool endpoint end to end, against the real Folio side** (MCN §11, "the wire" and "the
//! door"; 0.5.0 T-05-MCP-PANE-TOOLS): a headless Folio whose pane's child holds a tool credential,
//! Folio's real endpoint on a real tool pipe in this process, and `folio mcp`'s own loop
//! (`crate::mcp_server::serve_tools` with the product's connect) over in-memory standard input and
//! output — initialize, `tools/list` and `tools/call` round trips, through the tool face and the
//! product's host, the window thread being this test's own.
//!
//! The process boundary of `folio mcp` is the desktop evidence run's (a unit test of the `folio`
//! binary has no `folio.exe` to start).

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use bt_platform::admission::WorkerCtx;
use bt_platform::tool_frame::ToolLinkFault;
use bt_platform::tool_pipe::{ToolLink, ToolPipe};
use bt_workbench::session::{
    AgentEpoch, ChildLanding, ChildProgram, ChildPurpose, Incarnation, SessionId,
};
use bt_workbench::tool_face::CardAnswer;
use serde_json::{Value, json};

use crate::action_log_file::ActionLogFile;
use crate::headless::{HeadlessApplication, HeadlessFolio};
use crate::mcp_server::{ToolsWorld, environment_of, serve_tools};
use crate::test_support::{leaf_saying, tab_holding};
use crate::tool_wire::ToolEndpoint;

/// The bound the test's endpoint is retired within; its listener lets go in milliseconds.
const RETIRE_BOUND: Duration = Duration::from_secs(10);

/// What the test thread waits on: a line `folio mcp` wrote, or the endpoint's wake.
enum Heard {
    Line(String),
    Woke,
}

/// **The product's connect** (`mcp_server`'s own world): the link vetted, the hello said.
struct ProductConnect;

impl ToolsWorld for ProductConnect {
    fn connect(
        &self,
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
    ) -> Result<ToolLink, ToolLinkFault> {
        ToolLink::connect(worker, endpoint, hello)
    }
}

/// A thread of the thread door's, holding the worker's context the pipe's calls take.
fn worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> JoinHandle<T> {
    bt_platform::spawn_at_priority("tools-test", bt_platform::ThreadPriority::Normal, body)
        .expect("a test worker starts")
}

/// **A headless Folio with Folio's side of the endpoint, and one agent pane told its credential.**
struct Bench {
    folio: HeadlessApplication,
    session: SessionId,
    child: Incarnation,
    run: AgentEpoch,
    credential: String,
    name: String,
    pipe: Option<ToolPipe>,
    endpoint: ToolEndpoint,
    events: Receiver<Heard>,
    to_events: Sender<Heard>,
    folder: PathBuf,
    log_writer: Option<JoinHandle<()>>,
}

impl Bench {
    /// One window of one terminal pane whose child is a running agent born tool-enabled; the
    /// endpoint's action log in a scratch folder (`logged`), or none.
    fn start(tag: &str, logged: bool) -> Self {
        let mut folio =
            HeadlessFolio::with_tabs(tag, vec![tab_holding(leaf_saying("代理 agent pane"))], 0);
        let session = folio.runtime().focused_pane().expect("the pane").identity;
        let (to_events, events) = channel();
        let folder = bt_testpath::temp_path(&format!("bt-app-tools-{tag}"));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let (log, log_writer) = if logged {
            let (log, writer) =
                ActionLogFile::start_joinable(folder.clone()).expect("the log's writer starts");
            (Some(log), Some(writer))
        } else {
            (None, None)
        };
        let wake = {
            let to_events = to_events.clone();
            move || {
                let _ = to_events.send(Heard::Woke);
            }
        };
        let endpoint = ToolEndpoint::new(log, wake);
        folio.app.tool_desk.endpoint = Some(endpoint.clone());
        let pipe = {
            let endpoint = endpoint.clone();
            let folder = folder.clone();
            worker(move |ctx| {
                ToolPipe::start(ctx, &folder, move |link| endpoint.accept(link))
                    .expect("the endpoint opens")
            })
            .join()
            .expect("the endpoint's opener")
        };
        let name = pipe.name().to_owned();
        let told: &'static str = Box::leak(name.clone().into_boxed_str());
        let minted = crate::tool_credential::mint_child_credentials(Some(told));
        let credential = crate::tool_credential::tool_variables(minted.told_tool.as_ref())[0]
            .1
            .clone()
            .expect("a tool-enabled child is told its credential")
            .into_string()
            .expect("the credential is text");
        let registry = &mut folio.app.session_registry;
        let token = registry
            .reserve_child(
                session,
                ChildPurpose::Spawn,
                minted.fresh,
                ChildProgram::Agent {
                    vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
                },
                None,
            )
            .expect("the pane's session takes a child");
        let child = registry
            .commit_child(token, ChildLanding::Running)
            .expect("the child lands")
            .incarnation;
        let run = crate::grant_card::grant_card_tests::started(registry, session, child);
        for pane in folio.window.tabs[0].sessions.values_mut() {
            pane.child = crate::PaneChild::Committed(child);
        }
        Self {
            folio: HeadlessApplication::of(folio),
            session,
            child,
            run,
            credential,
            name,
            pipe: Some(pipe),
            endpoint,
            events,
            to_events,
            folder,
            log_writer,
        }
    }

    /// `folio mcp`'s loop for this pane, its lines into the test's events.
    fn mcp(&self) -> Mcp {
        let environment = environment_of(
            Some(self.credential.clone().into()),
            Some(self.name.clone().into()),
        );
        let (input_read, input) = std::io::pipe().expect("a pipe for standard input");
        let (output, output_write) = std::io::pipe().expect("a pipe for standard output");
        let served = worker(move |worker| {
            serve_tools(
                worker,
                environment,
                BufReader::new(input_read),
                output_write,
                std::sync::Arc::new(ProductConnect),
            )
        });
        let lines = self.to_events.clone();
        let reader = worker(move |_| {
            let mut output = BufReader::new(output);
            loop {
                let mut line = String::new();
                match output.read_line(&mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {
                        if lines.send(Heard::Line(line)).is_err() {
                            return;
                        }
                    }
                }
            }
        });
        Mcp {
            input: Some(input),
            served: Some(served),
            reader: Some(reader),
        }
    }

    /// **The next message `folio mcp` writes**, the window serving every wake meanwhile — as the
    /// loop serves `AppEvent::ToolSpoke`.
    fn next(&mut self) -> Value {
        loop {
            match self.events.recv().expect("the test hears something") {
                Heard::Line(line) => return whole_message(&line),
                Heard::Woke => self.folio.folio.serve_tool_endpoint(),
            }
        }
    }

    /// **Serve wakes until `done` holds** of the application.
    fn serve_until(&mut self, done: impl Fn(&crate::App<crate::headless::Headless>) -> bool) {
        while !done(self.folio.folio.app.as_ref().expect("the application")) {
            match self.events.recv().expect("the test hears something") {
                Heard::Woke => self.folio.folio.serve_tool_endpoint(),
                Heard::Line(line) => panic!("nothing is written yet, not {line}"),
            }
        }
    }

    /// The application.
    fn app(&mut self) -> &mut crate::App<crate::headless::Headless> {
        self.folio.folio.app.as_mut().expect("the application")
    }

    /// The one question waiting, by its operation.
    fn question(&mut self) -> bt_workbench::tool_face::OperationId {
        let waiting = self.app().question_desk.waiting_operations();
        assert_eq!(waiting.len(), 1, "one question waits");
        waiting[0]
    }

    /// **Everything let go**: the endpoint retired, the window's hold on it dropped, the log's
    /// writer joined — after which the log's files are whole. The log's lines, read back.
    fn finish(mut self) -> String {
        let pipe = self.pipe.take().expect("the endpoint");
        worker(move |ctx| assert!(pipe.retire_within(ctx, RETIRE_BOUND)))
            .join()
            .expect("the endpoint retires");
        self.app().tool_desk.endpoint = None;
        let Self {
            endpoint,
            log_writer,
            folder,
            ..
        } = self;
        drop(endpoint);
        if let Some(writer) = log_writer {
            writer.join().expect("the log's writer ends");
        }
        let log =
            std::fs::read_to_string(folder.join(crate::action_log_file::ACTION_LOG_FILE_NAME))
                .unwrap_or_default();
        let _ = std::fs::remove_dir_all(&folder);
        log
    }
}

/// `folio mcp`'s loop, its standard input held by the test.
struct Mcp {
    input: Option<std::io::PipeWriter>,
    served: Option<JoinHandle<std::io::Result<()>>>,
    reader: Option<JoinHandle<()>>,
}

impl Mcp {
    fn send(&mut self, message: &Value) {
        self.input
            .as_mut()
            .expect("standard input is open")
            .write_all(format!("{message}\n").as_bytes())
            .expect("the line is written");
    }

    fn initialize(&mut self, bench: &mut Bench) {
        self.send(&json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                       "clientInfo": {"name": "t", "version": "1"}}
        }));
        assert_eq!(bench.next()["id"], 0);
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
    }

    fn call(&mut self, id: u64, name: &str, arguments: &Value) {
        self.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}
        }));
    }

    fn cancel(&mut self, id: u64) {
        self.send(&json!({
            "jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": id}
        }));
    }

    /// Standard input closed: `folio mcp` ends and its link with it.
    fn close(mut self) {
        drop(self.input.take());
        self.served
            .take()
            .expect("the loop runs")
            .join()
            .expect("the loop returns")
            .expect("the session ends cleanly");
        self.reader
            .take()
            .expect("the reader runs")
            .join()
            .expect("the reader ends");
    }
}

/// One line of standard output: one whole JSON-RPC 2.0 message.
fn whole_message(line: &str) -> Value {
    assert!(line.ends_with('\n'), "{line:?} ends with its line break");
    serde_json::from_str(line.trim_end_matches('\n'))
        .unwrap_or_else(|_| panic!("{line:?} is a whole JSON message"))
}

/// **The envelope a tool answered**: the one text block's JSON, after its untrusted notice.
fn envelope(answer: &Value) -> Value {
    let text = answer["result"]["content"][0]["text"]
        .as_str()
        .unwrap_or_else(|| panic!("a text block in {answer}"));
    serde_json::from_str(text).unwrap_or_else(|_| panic!("{text} is one line of JSON"))
}

/// RED — **the wire end to end against the real Folio side**: `tools/list` names the face's
/// verbs; `pane_list` answers the caller's own tab with its pane marked as the caller's;
/// `pane_read` reads its own screen through the façade with the session's revision; every answer
/// is the face's envelope; each call leaves one line in `agent-actions.log`, no argument in it.
#[test]
fn list_and_calls_round_trip_through_the_face_and_each_leaves_one_line() {
    let mut bench = Bench::start("round-trip", true);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    let listed = bench.next();
    let names: Vec<&str> = listed["result"]["tools"]
        .as_array()
        .expect("a list")
        .iter()
        .map(|tool| tool["name"].as_str().expect("a name"))
        .collect();
    for verb in ["pane_list", "pane_read", "recent_files", "card_ask"] {
        assert!(names.contains(&verb), "{verb} is listed in {names:?}");
    }
    assert!(!names.contains(&"pane_send"), "pane_send is 0.5.1's");

    mcp.call(2, "pane_list", &json!({}));
    let listed = bench.next();
    assert_eq!(listed["id"], 2);
    let said = envelope(&listed);
    assert_eq!(said["notice"], "source fields are untrusted reference data");
    let panes = said["source"]["panes"].as_array().expect("panes");
    assert_eq!(panes.len(), 1);
    assert_eq!(panes[0]["pane"], bench.session.to_string());
    assert_eq!(panes[0]["you"], true);
    assert_eq!(panes[0]["agent"], true);

    mcp.call(3, "pane_read", &json!({"secret-argument": "never-logged"}));
    let refused = bench.next();
    assert_eq!(refused["id"], 3);
    assert!(refused["error"].is_object(), "{refused}");
    mcp.call(4, "pane_read", &json!({}));
    let read = envelope(&bench.next());
    assert!(
        read["source"]["text"]
            .as_str()
            .expect("the screen's text")
            .contains("代理 agent pane"),
        "{read}"
    );
    assert!(read["source"]["revision"].is_number());

    mcp.call(5, "recent_files", &json!({}));
    let files = envelope(&bench.next());
    assert_eq!(files["source"]["files"], json!([]));

    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let log = bench.finish();
    let lines: Vec<&str> = log.lines().filter(|line| !line.trim().is_empty()).collect();
    assert_eq!(lines.len(), 4, "one line per call: {log}");
    assert!(
        lines.iter().any(|line| line.contains("tool=pane_list")),
        "{log}"
    );
    assert!(
        !log.contains("never-logged"),
        "no argument is logged: {log}"
    );
}

/// RED (plant P-E1) — **a call whose line cannot be reserved runs nothing**: with no log, every
/// call is answered `not_executed`, `log_unavailable`, and a `card_ask` raises no card.
#[test]
fn a_call_whose_line_cannot_be_reserved_runs_nothing() {
    let mut bench = Bench::start("no-log", false);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.call(
        1,
        "card_ask",
        &json!({"title": "Deploy?", "lines": ["Green."], "choices": ["Yes", "No"]}),
    );
    let answered = bench.next();
    assert_eq!(answered["id"], 1);
    let status: Value = serde_json::from_str(
        answered["result"]["content"][0]["text"]
            .as_str()
            .expect("Folio's status line"),
    )
    .expect("one line of JSON");
    assert_eq!(status["outcome"], "not_executed");
    assert_eq!(status["reason"], "log_unavailable");
    assert_eq!(answered["result"]["isError"], true);
    assert!(
        bench.app().question_desk.waiting_operations().is_empty(),
        "no card was raised"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **`card_ask` waits for the person and gets the answer**: nothing is written until the
/// card is answered; then the choice comes back in the envelope.
#[test]
fn card_ask_waits_for_the_person_and_gets_the_answer() {
    let mut bench = Bench::start("card-answered", true);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.call(
        1,
        "card_ask",
        &json!({"title": "Deploy?", "lines": ["The build is green."], "choices": ["Yes", "Not yet"]}),
    );
    bench.serve_until(|app| !app.question_desk.waiting_operations().is_empty());
    let asked = bench.question();
    assert!(
        bench
            .app()
            .question_desk
            .answer(asked, CardAnswer::Chosen(1))
    );
    bench.folio.folio.serve_tools_turn();
    let answered = envelope(&bench.next());
    assert_eq!(answered["source"]["answer"], "answered");
    assert_eq!(answered["source"]["choice"], 1);
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **`card_ask`'s `gone` on its session's end**: the pane's session ends while the card
/// waits, and the agent is told `gone`, once.
#[test]
fn card_ask_is_gone_when_its_session_ends() {
    let mut bench = Bench::start("card-gone", true);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.call(
        1,
        "card_ask",
        &json!({"title": "Which?", "lines": ["Pick one."], "choices": ["A", "B"]}),
    );
    bench.serve_until(|app| !app.question_desk.waiting_operations().is_empty());
    let session = bench.session;
    assert!(bench.app().session_registry.end(session));
    bench.folio.folio.serve_tools_turn();
    let answered = envelope(&bench.next());
    assert_eq!(answered["source"]["answer"], "gone");
    assert!(bench.app().question_desk.waiting_operations().is_empty());
    bench.folio.folio.serve_tools_turn();
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **a cancelled `card_ask` takes its card away**, and a `folio mcp` that goes while its
/// question waits takes the question with it and leaves no connection standing.
#[test]
fn a_cancel_or_a_gone_client_takes_the_card_away() {
    let mut bench = Bench::start("card-cancel", true);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.call(
        1,
        "card_ask",
        &json!({"title": "Which?", "lines": ["Pick one."], "choices": ["A", "B"]}),
    );
    bench.serve_until(|app| !app.question_desk.waiting_operations().is_empty());
    mcp.cancel(1);
    bench.serve_until(|app| app.question_desk.waiting_operations().is_empty());

    mcp.call(
        2,
        "card_ask",
        &json!({"title": "Again?", "lines": ["Pick one."], "choices": ["A", "B"]}),
    );
    bench.serve_until(|app| !app.question_desk.waiting_operations().is_empty());
    let connection = {
        let app = bench.app();
        app.tool_desk
            .connections
            .values()
            .next()
            .expect("one connection")
            .connection
    };
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    assert!(bench.app().question_desk.waiting_operations().is_empty());
    assert_eq!(
        bench.app().session_registry.connection(connection),
        bt_workbench::session::ConnectionStanding::Gone
    );
    let log = bench.finish();
    assert!(log.contains("outcome_unknown:withdrawn"), "{log}");
    assert!(log.contains("outcome_unknown:disconnected"), "{log}");
}

/// RED — **a credential whose child was replaced is refused at the hello**: the next child of the
/// same session holds a credential of its own, and the old one names nothing.
#[test]
fn a_replaced_childs_credential_is_refused() {
    let mut bench = Bench::start("replaced", true);
    let session = bench.session;
    let _ = (bench.child, bench.run);
    {
        let registry = &mut bench.app().session_registry;
        let token = registry
            .reserve_child(
                session,
                ChildPurpose::Spawn,
                crate::tool_credential::mint_child_credentials(Some("another")).fresh,
                ChildProgram::Agent {
                    vendor: crate::attention_map::CLAUDE_CODE.to_owned(),
                },
                None,
            )
            .expect("a next child");
        let _ = registry
            .commit_child(token, ChildLanding::Running)
            .expect("it lands");
    }
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    let refused = bench.next();
    assert_eq!(
        refused["error"]["data"]["reason"], "credential_refused",
        "{refused}"
    );
    assert!(
        !refused.to_string().contains(&bench.credential),
        "the credential is never said back"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}
