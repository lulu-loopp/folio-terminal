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
use bt_platform::tool_frame::{ToolFrame, ToolFrameKind};
use bt_platform::tool_pipe::{ToolLink, ToolPipe};
use bt_workbench::session::{
    AgentEpoch, ChildLanding, ChildProgram, ChildPurpose, Incarnation, SessionId,
};
use bt_workbench::tool_face::tool_names::ServerId;
use bt_workbench::tool_face::{CardAnswer, HostedTool};
use serde_json::{Value, json};

use crate::action_log_file::ActionLogFile;
use crate::headless::{HeadlessApplication, HeadlessFolio};
use crate::mcp_server::{ToolsWorld, environment_of, serve_tools};
use crate::test_support::{leaf_saying, tab_holding};
use crate::tool_wire::ToolEndpoint;

/// A test's resolver for the endpoint's configuration roots.
type Resolver = std::sync::Arc<
    dyn Fn(&WorkerCtx, &str) -> Option<bt_workbench::grant::ConfigRoot> + Send + Sync,
>;

/// The bound the test's endpoint is retired within; its listener lets go in milliseconds.
const RETIRE_BOUND: Duration = Duration::from_secs(10);

/// What the test thread waits on: a line `folio mcp` wrote, or the endpoint's wake.
enum Heard {
    Line(String),
    Woke,
    /// A frame a test's raw link heard; `None` for the link's end.
    Frame(Option<ToolFrame>),
}

/// **The action log the endpoint is given**: one of its own; none at all; or one whose folder
/// another writer already holds, so every reservation comes back refused from the log's writer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LogKind {
    Own,
    None,
    HeldByAnother,
}

/// **The product's connect** (`mcp_server`'s own world): the link vetted, the hello said.
/// Where the agent's tab stands in the bench's one window.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CallerTab {
    /// The window's only tab, in front.
    Alone,
    /// Behind a person's tab, which is in front.
    Behind,
}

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
    /// The writer that holds the folder when another holds it.
    holder: Option<(ActionLogFile, JoinHandle<()>)>,
}

impl Bench {
    /// One window of one terminal pane whose child is a running agent born tool-enabled; the
    /// endpoint's action log in a scratch folder, as `log` says.
    fn start(tag: &str, log: LogKind) -> Self {
        Self::start_in(tag, log, CallerTab::Alone)
    }

    /// [`Self::start`], the agent's tab placed as `place` says: alone, or behind a person's tab
    /// (`TabId(1)`, in front) as `TabId(2)`.
    fn start_in(tag: &str, log: LogKind, place: CallerTab) -> Self {
        Self::start_at_home(tag, log, place, None)
    }

    /// [`Self::start_in`], the agent's hook naming `home` as its configuration folder.
    fn start_at_home(tag: &str, log: LogKind, place: CallerTab, home: Option<String>) -> Self {
        Self::start_resolving(tag, log, place, home, None)
    }

    /// [`Self::start_at_home`], the endpoint's roots asked of `resolver` when one is given — a
    /// test's, which it can hold back.
    fn start_resolving(
        tag: &str,
        log: LogKind,
        place: CallerTab,
        home: Option<String>,
        resolver: Option<Resolver>,
    ) -> Self {
        let agents = tab_holding(leaf_saying("代理 agent pane"));
        let (tabs, caller) = match place {
            CallerTab::Alone => (vec![agents], 0),
            CallerTab::Behind => {
                let mut behind = agents;
                behind.id = crate::TabId(2);
                (vec![tab_holding(leaf_saying("person")), behind], 1)
            }
        };
        let mut folio = HeadlessFolio::with_tabs(tag, tabs, 0);
        let session = folio.window.tabs[caller]
            .panes()
            .next()
            .expect("the pane")
            .1
            .identity;
        let (to_events, events) = channel();
        let folder = bt_testpath::temp_path(&format!("bt-app-tools-{tag}"));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let holder = (log == LogKind::HeldByAnother).then(|| {
            ActionLogFile::start_joinable(folder.clone()).expect("the holding writer starts")
        });
        if let Some((holding, _)) = &holder {
            // The holder takes the folder at its first reservation, and keeps it.
            let (held, taken) = channel();
            holding
                .reserve_line(move |slot| {
                    let _ = held.send(slot.is_ok());
                })
                .expect("the holder's reservation is queued");
            assert!(
                taken.recv().expect("the holder answers"),
                "the holder holds the folder"
            );
        }
        let (log, log_writer) = if log == LogKind::None {
            (None, None)
        } else {
            let (log, writer) =
                ActionLogFile::start_joinable(folder.clone()).expect("the log's writer starts");
            (Some(log), Some(writer))
        };
        let wake = {
            let to_events = to_events.clone();
            move || {
                let _ = to_events.send(Heard::Woke);
            }
        };
        let endpoint = match resolver {
            Some(resolver) => {
                ToolEndpoint::new_resolving(log, wake, move |worker: &WorkerCtx, spelled: &str| {
                    resolver(worker, spelled)
                })
            }
            None => ToolEndpoint::new(log, wake),
        };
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
        let run =
            crate::grant_card::grant_card_tests::started_at_home(registry, session, child, home);
        for pane in folio.window.tabs[caller].sessions.values_mut() {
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
            holder,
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
        self.next_unless(|_| None)
    }

    /// **[`Self::next`], refusing what must not happen meanwhile**: after each wake the window
    /// serves, `broken` is asked of the application, and what it names fails the test there and
    /// then — so an effect that should never run is seen when it runs, not waited out.
    fn next_unless(
        &mut self,
        broken: impl Fn(&crate::App<crate::headless::Headless>) -> Option<&'static str>,
    ) -> Value {
        loop {
            match self.events.recv().expect("the test hears something") {
                Heard::Line(line) => return whole_message(&line),
                Heard::Woke => {
                    self.folio.folio.serve_tool_endpoint();
                    if let Some(what) = broken(self.folio.folio.app.as_ref().expect("the app")) {
                        panic!("{what}");
                    }
                }
                Heard::Frame(frame) => panic!("no raw link is open, yet one heard {frame:?}"),
            }
        }
    }

    /// **The next frame a raw link heard**, the window serving every wake meanwhile.
    fn next_frame(&mut self) -> Option<ToolFrame> {
        loop {
            match self.events.recv().expect("the test hears something") {
                Heard::Frame(frame) => return frame,
                Heard::Woke => self.folio.folio.serve_tool_endpoint(),
                Heard::Line(line) => panic!("no MCP session is open, yet one wrote {line}"),
            }
        }
    }

    /// **A raw link to the endpoint, welcomed**: the product's client says the pane's credential,
    /// the window serves its hello, and every frame the link hears comes to the test's events.
    fn raw_link(&mut self) -> std::sync::Arc<ToolLink> {
        let hello = json!({"wire": 1, "credential": self.credential}).to_string();
        let name = self.name.clone();
        let connecting = worker(move |ctx| ToolLink::connect(ctx, &name, hello.as_bytes()));
        self.serve_until(|app| !app.tool_desk.connections.is_empty());
        let link = std::sync::Arc::new(
            connecting
                .join()
                .expect("the connect returns")
                .expect("the hello is welcomed"),
        );
        let reading = std::sync::Arc::clone(&link);
        let heard = self.to_events.clone();
        worker(move |ctx| {
            loop {
                match reading.receive(ctx) {
                    Ok(bt_platform::tool_frame::ToolHeard::Frame(frame)) => {
                        if heard.send(Heard::Frame(Some(frame))).is_err() {
                            return;
                        }
                    }
                    // Anything else is the link's end (the empty read of a pipe its server
                    // closed included).
                    _ => {
                        let _ = heard.send(Heard::Frame(None));
                        return;
                    }
                }
            }
        });
        link
    }

    /// **Serve wakes until `done` holds** of the application.
    fn serve_until(&mut self, done: impl Fn(&crate::App<crate::headless::Headless>) -> bool) {
        while !done(self.folio.folio.app.as_ref().expect("the application")) {
            match self.events.recv().expect("the test hears something") {
                Heard::Woke => self.folio.folio.serve_tool_endpoint(),
                Heard::Line(line) => panic!("nothing is written yet, not {line}"),
                Heard::Frame(frame) => panic!("nothing is heard yet, not {frame:?}"),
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
            holder,
            ..
        } = self;
        drop(endpoint);
        if let Some(writer) = log_writer {
            writer.join().expect("the log's writer ends");
        }
        if let Some((holding, writer)) = holder {
            drop(holding);
            writer.join().expect("the holding writer ends");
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
    let mut bench = Bench::start("round-trip", LogKind::Own);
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

/// **A `card_ask` whose line `log` cannot reserve**: answered `not_executed`, `log_unavailable`,
/// and no card is raised — a card that rises while the window serves fails the test there, so an
/// effect that runs without its line is seen when it runs rather than waited out.
fn a_call_on_a_log_that_cannot_reserve_runs_nothing(tag: &str, log: LogKind) {
    let mut bench = Bench::start(tag, log);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.call(
        1,
        "card_ask",
        &json!({"title": "Deploy?", "lines": ["Green."], "choices": ["Yes", "No"]}),
    );
    let answered = bench.next_unless(|app| {
        (!app.question_desk.waiting_operations().is_empty())
            .then_some("a card was raised for a call whose line was not reserved")
    });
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
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED (plant P-E1) — **a call whose line cannot be reserved runs nothing**: with no log at all.
#[test]
fn a_call_whose_line_cannot_be_reserved_runs_nothing() {
    a_call_on_a_log_that_cannot_reserve_runs_nothing("no-log", LogKind::None);
}

/// RED (plant P-E1) — **the log's writer refusing the line later runs nothing either**: another
/// writer holds the data folder's log, so the reservation is refused on the log's own thread,
/// after the call was heard, and the refusal reaches the face with the call.
#[test]
fn a_line_the_logs_writer_refuses_runs_nothing() {
    a_call_on_a_log_that_cannot_reserve_runs_nothing("log-held", LogKind::HeldByAnother);
}

/// RED (Codex's review of part 1, finding 2) — **a refused hello is ended by Folio**: a peer that
/// reads `refused` and stays connected still hears its connection end, and the connection keeps
/// its place against the bound until the window has heard that end.
#[test]
fn a_refused_hello_is_ended_by_folio_and_holds_its_place_until_then() {
    let mut bench = Bench::start("refused-held", LogKind::Own);
    let name = bench.name.clone();
    let hello = json!({"wire": 1, "credential": "not-a-credential"}).to_string();
    let peer = worker(move |ctx| {
        let (link, refused) = ToolLink::connect_keeping_a_refusal(ctx, &name, hello.as_bytes())
            .expect("the endpoint answers");
        // The peer says nothing more and does not close: only Folio can end this.
        // Anything but a whole frame is the link's end: an error, or the empty read a pipe its
        // server closed answers.
        let ended = loop {
            match link.receive(ctx) {
                Ok(bt_platform::tool_frame::ToolHeard::Frame(_)) => {}
                _ => break true,
            }
        };
        (refused, ended)
    });
    let endpoint = bench.endpoint.clone();
    // The hello is served and refused; until the link's end is heard, it holds its place.
    loop {
        match bench.events.recv().expect("the test hears something") {
            Heard::Woke => bench.folio.folio.serve_tool_endpoint(),
            other => panic!("only wakes here, not {:?}", matches!(other, Heard::Line(_))),
        }
        if bench.app().tool_desk.connections.is_empty() && endpoint.connections() == 0 {
            break;
        }
    }
    let (refused, ended) = peer.join().expect("the peer returns");
    assert_eq!(refused.as_deref(), Some("unknown_credential"));
    assert!(ended, "Folio ended the refused connection");
    assert_eq!(
        endpoint.connections(),
        0,
        "its place was given up at its end"
    );
    // The test's own hold on the endpoint goes before the log's writer is waited for.
    drop(endpoint);
    let _ = bench.finish();
}

/// RED (Codex's review of part 1, finding 3) — **a cancel is carried only for a call outstanding**:
/// a flood of cancels for ids never called, and a cancel after its call was answered, carry
/// nothing to the window and leave nothing kept; a cancel close behind its call — its line's
/// reservation still out, or the call already waiting — ends that call, whichever it meets.
#[test]
fn cancels_are_carried_only_for_calls_outstanding() {
    let mut bench = Bench::start("cancels", LogKind::Own);
    let link = bench.raw_link();
    let say = |frame: ToolFrame| {
        let link = std::sync::Arc::clone(&link);
        worker(move |ctx| link.send(ctx, &frame).expect("the frame is written"))
            .join()
            .expect("the writer returns");
    };
    for request in 1_000..1_200 {
        say(ToolFrame::new(ToolFrameKind::Cancel, request, Vec::new()));
    }
    say(ToolFrame::new(
        ToolFrameKind::Call,
        1,
        br#"{"name":"pane_list","arguments":{}}"#.to_vec(),
    ));
    let answered = bench.next_frame().expect("the call is answered");
    assert_eq!(
        (answered.kind, answered.request),
        (ToolFrameKind::Answered, 1)
    );
    say(ToolFrame::new(ToolFrameKind::Cancel, 1, Vec::new()));
    say(ToolFrame::new(ToolFrameKind::List, 2, b"{}".to_vec()));
    let listed = bench.next_frame().expect("the list is answered");
    assert_eq!((listed.kind, listed.request), (ToolFrameKind::Listed, 2));
    assert!(
        bench.app().tool_desk.cancelled_early.is_empty(),
        "no cancel of an id never called, or of a call answered, is kept"
    );
    let card = br#"{"name":"card_ask","arguments":{"title":"Now?","lines":["Pick."],"choices":["A","B"]}}"#;
    say(ToolFrame::new(ToolFrameKind::Call, 3, card.to_vec()));
    say(ToolFrame::new(ToolFrameKind::Cancel, 3, Vec::new()));
    let ended = bench.next_frame().expect("the cancelled call is answered");
    assert_eq!((ended.kind, ended.request), (ToolFrameKind::Answered, 3));
    let body = String::from_utf8(ended.body).expect("text");
    assert!(
        body.contains("not_executed") || body.contains("outcome_unknown"),
        "the call ended by its cancel: {body}"
    );
    assert!(bench.app().question_desk.waiting_operations().is_empty());
    assert!(bench.app().tool_desk.cancelled_early.is_empty());
    link_closed(&mut bench, link);
    let _ = bench.finish();
}

/// RED (review P2-11; Codex's part-2 r2 review, P2-7) — **a call refused *busy* parks nothing, and
/// a cancel kept for it is let go**: the window kept a cancel for request 7 while its line's
/// reservation was out (as it does for a call not here yet); the inbox then has no room, so the
/// reader answers the call *busy* on its own thread and the window never sees it. The full inbox
/// is not grown by the refusal, and the window's next look lets the kept cancel go — the call it
/// was kept for is outstanding no more — so nothing is left to meet a later call that reuses the
/// id.
///
/// MUTATION: park a cleanup message for every refusal — the inbox grows past its bound; keep the
/// cancel past the window's look — it stays.
#[test]
fn a_call_refused_busy_parks_nothing_and_its_kept_cancel_is_let_go() {
    let mut bench = Bench::start("cancel-busy", LogKind::None);
    let link = bench.raw_link();
    let say = |frame: ToolFrame| {
        let link = std::sync::Arc::clone(&link);
        worker(move |ctx| link.send(ctx, &frame).expect("the frame is written"))
            .join()
            .expect("the writer returns");
    };
    let on = *bench
        .app()
        .tool_desk
        .connections
        .keys()
        .next()
        .expect("the raw link is welcomed");
    // The first call this connection carries is its instance 0.
    bench.app().tool_desk.cancelled_early.insert((on, 7, 0));
    for request in 0..crate::tool_wire::TOOL_INBOX_BOUND as u64 {
        say(ToolFrame::new(
            ToolFrameKind::List,
            100 + request,
            b"{}".to_vec(),
        ));
    }
    // Each park wakes the loop: the wakes are the completion signal, and the window serves none.
    while bench.endpoint.inbox_len() < crate::tool_wire::TOOL_INBOX_BOUND {
        let _ = bench.events.recv().expect("a wake");
    }
    for round in 0..3 {
        say(ToolFrame::new(
            ToolFrameKind::Call,
            7,
            br#"{"name":"pane_list","arguments":{}}"#.to_vec(),
        ));
        // The window is not served: a wake is passed over, the answer is the reader's own.
        let busy = loop {
            if let Heard::Frame(frame) = bench.events.recv().expect("the test hears something") {
                break frame.expect("the call is answered busy");
            }
        };
        assert_eq!((busy.kind, busy.request), (ToolFrameKind::Answered, 7));
        assert!(
            String::from_utf8_lossy(&busy.body).contains("busy"),
            "round {round}: refused busy"
        );
        assert_eq!(
            bench.endpoint.inbox_len(),
            crate::tool_wire::TOOL_INBOX_BOUND,
            "round {round}: the refusal parked nothing"
        );
    }
    bench.folio.folio.serve_tool_endpoint();
    assert!(
        bench.app().tool_desk.cancelled_early.is_empty(),
        "the kept cancel went with its call"
    );
    link_closed(&mut bench, link);
    let _ = bench.finish();
}

/// RED (Codex's part-2 r3 review, P2-3) — **a page whose worker cannot start opens nothing**:
/// the lane has a place, the system refuses the worker's thread — the open is refused `busy`
/// with why, the seat made for the page is taken back, no page waits, and the place is given
/// back; no disk answer is invented and no pane answers `Ready`.
///
/// MUTATION: let the unstarted answer's drop park its timeout — a page lands unread and the open
/// answers `Ready`.
#[test]
fn a_page_whose_worker_cannot_start_is_refused_busy_and_leaves_no_seat() {
    let folder = bt_testpath::temp_path("bt-app-tool-desk-page-worker-refused");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let page = folder.join("page.html");
    std::fs::write(&page, "<p>a page</p>").expect("the page");
    let mut bench = Bench::start_in("page-worker-refused", LogKind::Own, CallerTab::Alone);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let callers = callers_index(&mut bench);
    let seats_before = bench.folio.runtime().window.tabs[callers]
        .seats
        .pane_count();
    crate::tool_wire::ToolEndpoint::fail_the_next_page_worker();
    mcp.call(
        1,
        "pane_open",
        &json!({"kind": "preview", "path": page.to_str().expect("a Unicode path")}),
    );
    let answered = bench.next();
    assert_eq!(answered["id"], 1);
    let said = answered.to_string();
    assert!(
        said.contains("busy") && said.contains("could not start the worker"),
        "{said}"
    );
    assert!(!said.contains("\"pane\""), "no pane answered: {said}");
    assert_eq!(
        bench.folio.runtime().window.tabs[callers]
            .seats
            .pane_count(),
        seats_before,
        "the page's seat was taken back"
    );
    assert!(bench.app().tool_desk.pages.is_empty(), "no page waits");
    assert_eq!(
        bench.endpoint.resolvers_running(),
        0,
        "the place was given back"
    );
    assert_eq!(bench.endpoint.inbox_len(), 0, "no disk answer was parked");
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
    let _ = std::fs::remove_dir_all(&folder);
}

/// RED (Codex's part-2 r3 review, P2-7) — **wire cancels during a full inbox keep nothing**: with
/// the window stalled and its inbox full, a call whose line's reservation is out is cancelled on
/// the wire, then refused *busy* when the reservation lands — three rounds. The inbox stays at its
/// bound and no cancel is kept for the window: each went with its call.
///
/// MUTATION: park the cancel in the inbox — the inbox grows past its bound by one per round.
#[test]
fn wire_cancels_during_a_full_inbox_keep_nothing() {
    let mut bench = Bench::start("cancel-busy-wire", LogKind::Own);
    let link = bench.raw_link();
    let say = |frame: ToolFrame| {
        let link = std::sync::Arc::clone(&link);
        worker(move |ctx| link.send(ctx, &frame).expect("the frame is written"))
            .join()
            .expect("the writer returns");
    };
    for request in 0..crate::tool_wire::TOOL_INBOX_BOUND as u64 {
        say(ToolFrame::new(
            ToolFrameKind::List,
            100 + request,
            b"{}".to_vec(),
        ));
    }
    while bench.endpoint.inbox_len() < crate::tool_wire::TOOL_INBOX_BOUND {
        let _ = bench.events.recv().expect("a wake");
    }
    for round in 0..3 {
        say(ToolFrame::new(
            ToolFrameKind::Call,
            7,
            br#"{"name":"pane_list","arguments":{}}"#.to_vec(),
        ));
        say(ToolFrame::new(ToolFrameKind::Cancel, 7, Vec::new()));
        let busy = loop {
            if let Heard::Frame(frame) = bench.events.recv().expect("the test hears something") {
                break frame.expect("the call is answered busy");
            }
        };
        assert_eq!((busy.kind, busy.request), (ToolFrameKind::Answered, 7));
        assert_eq!(
            bench.endpoint.inbox_len(),
            crate::tool_wire::TOOL_INBOX_BOUND,
            "round {round}: nothing parked past the bound"
        );
        assert_eq!(
            bench.endpoint.untaken_cancels(),
            0,
            "round {round}: the cancel went with its call"
        );
    }
    link_closed(&mut bench, link);
    let _ = bench.finish();
}

/// The raw link closed from the test's side — its last hold let go, so its handle closes — and
/// the window's hearing of its end.
fn link_closed(bench: &mut Bench, link: std::sync::Arc<ToolLink>) {
    worker(move |ctx| link.close(ctx))
        .join()
        .expect("the link closes");
    loop {
        match bench.events.recv().expect("the test hears something") {
            Heard::Woke => bench.folio.folio.serve_tool_endpoint(),
            Heard::Frame(None) => {}
            Heard::Frame(Some(_)) | Heard::Line(_) => {}
        }
        if bench.app().tool_desk.connections.is_empty() && bench.endpoint.connections() == 0 {
            return;
        }
    }
}

/// RED (Codex's review of part 1, finding 4) — **publishing the hosted servers' tools changes the
/// list and tells every connection**: `folio mcp` hears `notifications/tools/list_changed`, and its
/// next `tools/list` holds the hosted tool under its exported name with Folio's annotation.
#[test]
fn publishing_hosted_tools_changes_the_list_and_tells_each_connection() {
    let mut bench = Bench::start("published", LogKind::Own);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.send(&json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    let before = bench.next();
    assert_eq!(before["id"], 1);
    let unexported = bench.app().publish_hosted_tools(&[HostedTool {
        server: ServerId::parse("files").expect("an id"),
        tool: "search".to_owned(),
        class: bt_workbench::tool_face::ToolClass::Read,
        generation: bt_workbench::grant::Generation::new(1),
        description: "Search the files.".to_owned(),
        input_schema: r#"{"type":"object"}"#.to_owned(),
    }]);
    assert!(unexported.is_empty(), "{unexported:?}");
    let told = bench.next();
    assert_eq!(told["method"], "notifications/tools/list_changed", "{told}");
    mcp.send(&json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}));
    let after = bench.next();
    let hosted = after["result"]["tools"]
        .as_array()
        .expect("a list")
        .iter()
        .find(|tool| tool["name"] == "files__search")
        .cloned()
        .unwrap_or_else(|| panic!("the hosted tool is listed: {after}"));
    assert_eq!(hosted["annotations"]["readOnlyHint"], true);
    assert_eq!(hosted["description"], "Search the files.");
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED — **`card_ask` waits for the person and gets the answer**: nothing is written until the
/// card is answered; then the choice comes back in the envelope.
#[test]
fn card_ask_waits_for_the_person_and_gets_the_answer() {
    let mut bench = Bench::start("card-answered", LogKind::Own);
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
            .answer(asked, CardAnswer::Chosen(1), |_| true)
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
    let mut bench = Bench::start("card-gone", LogKind::Own);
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
    let mut bench = Bench::start("card-cancel", LogKind::Own);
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
    let mut bench = Bench::start("replaced", LogKind::Own);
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

/// **Where the keyboard is**: the tab in front, and each tab's layout focus and focused pane.
fn focus_of(bench: &mut Bench) -> (usize, String) {
    let runtime = bench.folio.runtime();
    let tabs: Vec<String> = runtime
        .window
        .tabs
        .iter()
        .map(|tab| format!("{:?}/{:?}", tab.seats.focus(), tab.focused_leaf))
        .collect();
    (runtime.window.active_tab, tabs.join(" "))
}

/// **`pane_open` called and carried**: the face admits it, the window opens it after the call,
/// and the open is answered on the same serve.
fn pane_opened(bench: &mut Bench, mcp: &mut Mcp, id: u64, arguments: &Value) -> Value {
    mcp.call(id, "pane_open", arguments);
    let answered = bench.next();
    assert_eq!(answered["id"], id);
    envelope(&answered)
}

/// The caller's tab's index in the bench's window.
fn callers_index(bench: &mut Bench) -> usize {
    let session = bench.session;
    bench
        .folio
        .runtime()
        .window
        .tabs
        .iter()
        .position(|tab| tab.panes().any(|(_, pane)| pane.identity == session))
        .expect("the caller's tab")
}

/// RED — **`pane_open` on the real host, in the caller's tab in front and behind**: a shell and
/// a preview open beside the caller, each answered with its pane's id and the caller's tab, and
/// nothing moves the keyboard — the tab in front stays in front, every tab's focus stays where it
/// was. The preview pane shows the file and its id is the one its pane was minted; the person's
/// tab activity does not hear of it (the agent's open is not the person's). An `agent` naming a
/// shell's profile is refused before anything opens.
///
/// MUTATION: `focus_seat(leaf.seat)` after the split in `open_a_preview_for_an_agent` — the focus
/// moves; `OpenedBy::Person` there — the tab's activity names the file.
#[test]
fn pane_open_opens_beside_the_caller_in_front_and_behind_with_no_focus_moved() {
    let folder = bt_testpath::temp_path("bt-app-tools-pane-open-files");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let file = folder.join("notes.txt");
    std::fs::write(&file, "an agent's notes\n").expect("the file is written");
    for (tag, place) in [
        ("pane-open-front", CallerTab::Alone),
        ("pane-open-behind", CallerTab::Behind),
    ] {
        let mut bench = Bench::start_in(tag, LogKind::Own, place);
        let mut mcp = bench.mcp();
        mcp.initialize(&mut bench);
        let index = callers_index(&mut bench);
        let tab_id = bench.folio.runtime().window.tabs[index].id;
        let before = focus_of(&mut bench);

        let shell = pane_opened(&mut bench, &mut mcp, 1, &json!({"kind": "shell"}));
        assert_eq!(shell["source"]["tab"], tab_id.0.to_string(), "{place:?}");
        let shell_pane = shell["source"]["pane"].as_str().expect("the new pane's id");
        assert_eq!(shell_pane.len(), 32, "{shell}");
        {
            let runtime = bench.folio.runtime();
            let panes: Vec<String> = runtime.window.tabs[index]
                .panes()
                .map(|(_, pane)| pane.identity.to_string())
                .collect();
            assert_eq!(panes.len(), 2, "the shell beside the caller: {panes:?}");
            assert!(panes.iter().any(|pane| pane == shell_pane), "{place:?}");
        }
        assert_eq!(
            focus_of(&mut bench),
            before,
            "{place:?}: a shell moved no focus"
        );

        let path = file.to_str().expect("a Unicode path");
        let preview = pane_opened(
            &mut bench,
            &mut mcp,
            2,
            &json!({"kind": "preview", "path": path}),
        );
        let preview_pane = preview["source"]["pane"]
            .as_str()
            .expect("the preview's id")
            .to_owned();
        assert_eq!(preview_pane.len(), 32, "{preview}");
        assert_eq!(preview["source"]["tab"], tab_id.0.to_string());
        {
            let runtime = bench.folio.runtime();
            let tab = &runtime.window.tabs[index];
            let minted: Vec<String> = tab
                .seats
                .preview_seats()
                .into_iter()
                .filter_map(|seat| {
                    tab.preview_panes
                        .get(crate::PreviewSurface::Seat(tab.leaf_here(seat)))
                        .map(|pane| pane.tool_id.get().to_string())
                })
                .collect();
            assert_eq!(minted, std::slice::from_ref(&preview_pane), "{place:?}");
            // The document landed in the named tab — its pane on the file, its buffer in that
            // tab's own pool, whichever tab is in front.
            let landed: Vec<crate::preview::PreviewSource> = tab
                .seats
                .preview_seats()
                .into_iter()
                .filter_map(|seat| {
                    tab.preview_panes
                        .get(crate::PreviewSurface::Seat(tab.leaf_here(seat)))
                        .and_then(|pane| pane.source().cloned())
                })
                .collect();
            assert_eq!(landed.len(), 1, "{place:?}: the pane is on the file");
            assert!(
                tab.preview_pool.get(&landed[0]).is_some(),
                "{place:?}: its buffer is in the named tab's pool"
            );
            assert!(
                tab.activity.activity_entries().is_empty(),
                "{place:?}: the agent's open is not the person's"
            );
        }
        assert_eq!(
            focus_of(&mut bench),
            before,
            "{place:?}: a preview moved no focus"
        );

        mcp.call(3, "pane_open", &json!({"kind": "agent", "profile": "pwsh"}));
        let refused = bench.next();
        assert!(
            refused["error"].is_object() || refused["result"]["isError"] == true,
            "{refused}"
        );
        assert_eq!(focus_of(&mut bench), before);

        mcp.close();
        bench.serve_until(|app| app.tool_desk.connections.is_empty());
        let _ = bench.finish();
    }
    let _ = std::fs::remove_dir_all(&folder);
}

/// RED — **`pane_focus` on the real host is a card every time, and its Allow takes the road a
/// notification's click takes**: the agent's own pane in the tab behind is named; nothing moves
/// until the card's Allow, after which its tab is in front with that pane focused. The same call
/// again raises its card again.
///
/// MUTATION: drop `asked_every_time()` from `pane_focus`'s ask — the second call raises no card.
#[test]
fn pane_focus_waits_on_its_card_every_time_and_its_allow_brings_the_pane_forward() {
    let mut bench = Bench::start_in("pane-focus", LogKind::Own, CallerTab::Behind);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let own = bench.session.to_string();
    let index = callers_index(&mut bench);
    let before = focus_of(&mut bench);
    assert_eq!(before.0, 0, "the person's tab is in front");
    for round in 0..2_u64 {
        mcp.call(10 + round, "pane_focus", &json!({"pane": own}));
        bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
        if round == 0 {
            assert_eq!(
                focus_of(&mut bench),
                before,
                "nothing moves before the Allow"
            );
        }
        let asked = *bench
            .app()
            .host_roads
            .grant_asks
            .values()
            .next()
            .expect("the card");
        let app = bench.app();
        assert!(app.grant_desk.press_grant_verb(
            asked,
            crate::grant_card::GrantVerb::Allow,
            |_| true,
            &app.grant_store,
        ));
        // The answer's turn carries the focus out; the next turn answers it, after the move.
        bench.folio.folio.serve_tools_turn();
        bench.folio.folio.serve_tools_turn();
        let answered = bench.next();
        assert_eq!(answered["id"], 10 + round);
        assert!(answered["error"].is_null(), "{answered}");
        let session = bench.session;
        let runtime = bench.folio.runtime();
        assert_eq!(
            runtime.window.active_tab, index,
            "the pane's tab is in front"
        );
        let tab = &runtime.window.tabs[index];
        let focused = tab.sessions[&tab.focused_leaf].identity;
        assert_eq!(focused, session, "the pane is focused");
    }
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED (Codex's part-2 r2 review, P2-1) — **`pane_focus` answers `focused` only when the keys go
/// to the pane**: the caller's tab is the window's only one, so no tab moves; Find is open and
/// holds the keyboard. The Allow lets Find's field go and the pane is focused — the next
/// keystroke is the shell's — before `focused` is answered.
///
/// MUTATION: skip `release_the_keyboard_to_the_tree` — Find keeps the keys and the answer is
/// `focus_failed`; answer from the layout's focus alone — `focused` while Find holds the keys.
#[test]
fn pane_focus_takes_the_keys_from_find_before_it_answers_focused() {
    let mut bench = Bench::start_in("pane-focus-find", LogKind::Own, CallerTab::Alone);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let own = bench.session.to_string();
    {
        let runtime = bench.folio.runtime();
        let index = runtime.window.active_tab;
        let seat = runtime.window.tabs[index].focused_leaf;
        runtime.window.search.open(seat);
        runtime.window.search.focus();
        assert!(runtime.window.search.is_focused(), "Find holds the keys");
        assert!(!runtime.keyboard_owner_is_a_shell());
    }
    mcp.call(1, "pane_focus", &json!({"pane": own}));
    bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
    let asked = *bench
        .app()
        .host_roads
        .grant_asks
        .values()
        .next()
        .expect("the card");
    let app = bench.app();
    assert!(app.grant_desk.press_grant_verb(
        asked,
        crate::grant_card::GrantVerb::Allow,
        |_| true,
        &app.grant_store,
    ));
    bench.folio.folio.serve_tools_turn();
    bench.folio.folio.serve_tools_turn();
    let answered = bench.next();
    assert_eq!(answered["id"], 1);
    assert_eq!(envelope(&answered)["source"]["focused"], own, "{answered}");
    let runtime = bench.folio.runtime();
    assert!(!runtime.window.search.is_focused(), "Find let the keys go");
    assert!(
        runtime.keyboard_owner_is_a_shell(),
        "the next keystroke is the pane's"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

/// RED (Codex's part-2 review, P2-3 and P2-5) — **an agent's page opens through a worker and is
/// named by one id everywhere**: `pane_open` of a local page asks the disk for its file on the
/// resolver lane, not on the window thread; once its answer lands the open's id is the one
/// `pane_list` names that pane by. (A headless window hosts no engine, so the page here is one the
/// disk does not have: the worker's answer lands the disk's own card on the pane, by the same road
/// a page takes; a page that lands is named by `seat_pane` for the answer and the list alike.)
///
/// MUTATION: answer the open with the preview's own id while the page stands as a browser pane —
/// `pane_list` names another id; land the page at once — the open is answered before any worker
/// was asked.
#[test]
fn an_agents_page_opens_through_a_worker_and_is_named_by_one_id() {
    let folder = bt_testpath::temp_path("bt-app-tool-desk-page-id");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let file = folder.join("gone.html");
    let mut bench = Bench::start("pane-open-page", LogKind::Own);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    mcp.call(
        1,
        "pane_open",
        &json!({"kind": "preview", "path": file.to_str().expect("a Unicode path")}),
    );
    bench.serve_until(|app| !app.tool_desk.pages.is_empty());
    let opened = envelope(&bench.next());
    assert!(bench.app().tool_desk.pages.is_empty(), "its page landed");
    let pane = opened["source"]["pane"]
        .as_str()
        .unwrap_or_else(|| panic!("the new pane's id: {opened}"))
        .to_owned();
    mcp.call(2, "pane_list", &json!({}));
    let listed = envelope(&bench.next());
    assert!(
        listed.to_string().contains(&format!("\"{pane}\"")),
        "pane_list names the pane by the id its open answered: {listed}"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
    let _ = std::fs::remove_dir_all(&folder);
}

/// RED (Codex's part-2 r2 review, P1-2) — **a background page's refusal is its own tab's**: the
/// front tab holds an edited copy of `gone.html`; an agent in the tab behind opens that missing
/// page. The disk's refusal lands on the buffer of the tab behind, and the front tab's copy keeps
/// its text, its dirty bit and its history (its revision, which a replaced body moves).
///
/// MUTATION: refuse through the front tab's pool (`self.preview_pool`) — the front copy is emptied
/// and the tab behind holds no refusal.
#[test]
fn a_background_pages_refusal_leaves_the_front_tabs_edited_copy_whole() {
    let folder = bt_testpath::temp_path("bt-app-tool-desk-page-refused-behind");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let file = folder.join("gone.html");
    let mut bench = Bench::start_in("pane-open-page-behind", LogKind::Own, CallerTab::Behind);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let behind = callers_index(&mut bench);
    let source = crate::preview::PreviewSource::file(&file);
    let (front, edited) = {
        let runtime = bench.folio.runtime();
        let front = runtime.window.active_tab;
        let mut buffer = crate::preview::PreviewBuffer::new(source.clone(), "gone.html".to_owned());
        buffer.accept(crate::preview::HeadOutcome::Read {
            text: "<p>the file</p>".to_owned(),
            truncated: false,
            mtime: None,
            bytes: None,
            content_says_text: true,
            encoding: crate::preview::HeadEncoding::Utf8,
            lossy: false,
        });
        assert!(buffer.edit_content(|content| {
            content.push_str("<p>typed here</p>");
            true
        }));
        let edited = (
            buffer.text().map(str::to_owned),
            buffer.dirty(),
            buffer.revision(),
        );
        let _held = runtime.window.tabs[front].preview_pool.insert(buffer);
        (front, edited)
    };
    assert_ne!(front, behind, "the caller's tab is behind");
    assert!(edited.1, "the front copy has unsaved edits");

    mcp.call(
        1,
        "pane_open",
        &json!({"kind": "preview", "path": file.to_str().expect("a Unicode path")}),
    );
    bench.serve_until(|app| !app.tool_desk.pages.is_empty());
    let _opened = bench.next();
    {
        let runtime = bench.folio.runtime();
        let kept = runtime.window.tabs[front]
            .preview_pool
            .get(&source)
            .expect("the front copy");
        assert_eq!(
            (
                kept.text().map(str::to_owned),
                kept.dirty(),
                kept.revision()
            ),
            edited,
            "the front tab's edited copy is untouched"
        );
        let refused = runtime.window.tabs[behind]
            .preview_pool
            .get(&source)
            .expect("the page's buffer in the tab behind");
        assert!(
            matches!(refused.load(), crate::preview::PreviewLoad::Refused(_)),
            "the tab behind holds the disk's refusal: {:?}",
            refused.load()
        );
    }
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
    let _ = std::fs::remove_dir_all(&folder);
}

/// RED (review P2-2) — **`pane_focus` on a preview seat focuses that seat and answers after**:
/// the agent opens a preview in its tab behind, then names it; after the card's Allow its tab is in
/// front, the layout's focus is on the preview's seat (no terminal holds it), and the answer says
/// `focused` with the preview's id.
///
/// MUTATION: walk the notification's route alone (its terminal-only seat check) — the preview's
/// seat is not focused and the answer is `focus_failed`.
#[test]
fn pane_focus_on_a_preview_seat_focuses_that_seat() {
    let folder = bt_testpath::temp_path("bt-app-tool-desk-focus-preview");
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a scratch folder");
    let file = folder.join("notes.md");
    std::fs::write(
        &file, "# Notes
",
    )
    .expect("a file to preview");
    let mut bench = Bench::start_in("pane-focus-preview", LogKind::Own, CallerTab::Behind);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let index = callers_index(&mut bench);
    let opened = pane_opened(
        &mut bench,
        &mut mcp,
        1,
        &json!({"kind": "preview", "path": file.to_str().expect("a Unicode path")}),
    );
    let preview = opened["source"]["pane"]
        .as_str()
        .expect("the preview's id")
        .to_owned();
    mcp.call(2, "pane_focus", &json!({"pane": preview}));
    bench.serve_until(|app| !app.host_roads.grant_asks.is_empty());
    let asked = *bench
        .app()
        .host_roads
        .grant_asks
        .values()
        .next()
        .expect("the card");
    let app = bench.app();
    assert!(app.grant_desk.press_grant_verb(
        asked,
        crate::grant_card::GrantVerb::Allow,
        |_| true,
        &app.grant_store,
    ));
    bench.folio.folio.serve_tools_turn();
    bench.folio.folio.serve_tools_turn();
    let answered = bench.next();
    assert_eq!(answered["id"], 2);
    let focused = envelope(&answered);
    assert_eq!(focused["source"]["focused"], preview, "{answered}");
    let runtime = bench.folio.runtime();
    assert_eq!(
        runtime.window.active_tab, index,
        "the preview's tab is in front"
    );
    let tab = &runtime.window.tabs[index];
    let seat = tab.seats.focus();
    assert!(
        tab.preview_panes
            .get(crate::PreviewSurface::Seat(tab.leaf_here(seat)))
            .is_some_and(|pane| pane.tool_id.get().to_string() == preview),
        "the preview's seat holds the focus"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
    let _ = std::fs::remove_dir_all(&folder);
}

/// RED — **`pane_read` across a move keeps its revision source**: the caller's pane read, then
/// moved into the other tab, read again by the same id — the same screen, a revision that did not
/// go back.
///
/// MUTATION: key the revision by the pane's seat — the moved pane's revision starts again.
#[test]
fn pane_read_across_a_move_keeps_its_revision_source() {
    let mut bench = Bench::start_in("pane-read-moved", LogKind::Own, CallerTab::Behind);
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);
    let own = bench.session.to_string();
    mcp.call(1, "pane_read", &json!({"pane": own}));
    let first = envelope(&bench.next());
    let revision = first["source"]["revision"].as_u64().expect("a revision");
    {
        let mut runtime = bench.folio.runtime();
        let index = runtime
            .window
            .tabs
            .iter()
            .position(|tab| tab.id == crate::TabId(2))
            .expect("the caller's tab");
        let seat = *runtime.window.tabs[index]
            .panes()
            .next()
            .expect("the caller's pane")
            .0;
        let leaf = runtime.window.tabs[index].leaf_here(seat);
        let target = runtime.window.tabs[0].id;
        assert!(
            runtime
                .move_pane_across_tabs(
                    leaf,
                    target,
                    crate::seats::LayoutAim::Rim(crate::seats::DropEdge::Right),
                )
                .expect("the move is answered"),
            "the pane moved"
        );
    }
    mcp.call(2, "pane_read", &json!({"pane": own}));
    let second = envelope(&bench.next());
    assert_eq!(second["source"]["text"], first["source"]["text"]);
    assert!(
        second["source"]["revision"].as_u64().expect("a revision") >= revision,
        "{first} then {second}"
    );
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

#[path = "question_strip_tests.rs"]
mod question_strip_tests;

#[path = "tool_root_hop_tests.rs"]
mod tool_root_hop_tests;

#[path = "tool_pane_open_tests.rs"]
mod tool_pane_open_tests;

/// The test's engine on the agent's own Blank, seated beside its pane in the tab in front.
fn an_agents_browser_with_a_test_engine(
    bench: &mut Bench,
    address: &str,
) -> (
    crate::LeafId,
    std::rc::Rc<std::cell::RefCell<crate::webhost::ScriptedPage>>,
) {
    use crate::agent_browsers::tests::{browser_pane, callers_seat, seated};
    let opener = bt_workbench::session::BrowserOpener {
        session: bench.session,
        incarnation: bench.child,
        run: Some(bench.run),
    };
    let page = std::rc::Rc::new(std::cell::RefCell::new(crate::webhost::ScriptedPage {
        address: Some(address.to_owned()),
        ..crate::webhost::ScriptedPage::default()
    }));
    let mut runtime = bench.folio.runtime();
    let beside = callers_seat(&runtime, 0);
    let leaf = seated(&mut runtime, 0, beside, browser_pane(1), opener);
    let seat = runtime.window.web.get_mut(&leaf).expect("the seat");
    seat.script_the_page(std::rc::Rc::clone(&page));
    // The pane is at its page: the open that made it was answered.
    seat.its_open_answered();
    (leaf, page)
}

/// RED — **a page call end to end through the product's tool host** (0.5.0 T-05-BROWSER-TOOLS on
/// ticket 24's host): the face admits `browser_read`, the host finds the pane is the caller's own
/// and queues the call, the turn carries it out — the page is asked — and its answer, by the
/// window's own road, reaches the face on the next tools turn and the wire with it. **A refusal
/// that needs the pane comes the same way, after the face's call**: a second `browser_navigate`
/// while the first is on its way is queued, refused `busy` when it is carried out, and answered by
/// the tools turn that ends the endpoint's serve — the first still waiting on its own end.
///
/// MUTATION: drop `carry_page_orders` from `with_tool_face`, or the page answers' loop from
/// `serve_tools_turn`.
#[test]
fn a_page_call_runs_through_the_products_host_and_its_refusal_comes_in_the_same_serve() {
    let mut bench = Bench::start("page-call", LogKind::Own);
    let (leaf, page) =
        an_agents_browser_with_a_test_engine(&mut bench, "https://news.example.org/");
    let pane = crate::agent_browsers::tests::browser_pane(1).to_string();
    let mut mcp = bench.mcp();
    mcp.initialize(&mut bench);

    mcp.call(1, "browser_read", &json!({"pane": pane}));
    bench.serve_until(|app| {
        !page.borrow().asked.is_empty() || !app.page_tools.pending_refusals().is_empty()
    });
    assert_eq!(
        bench.app().page_tools.pending_refusals(),
        Vec::<&str>::new(),
        "the read was carried out, not refused"
    );
    let (ask, request) = page
        .borrow()
        .asked
        .last()
        .cloned()
        .expect("the page was asked");
    assert!(
        request
            .as_deref()
            .is_some_and(|request| request.contains(r#""kind":"read""#)),
        "{request:?}"
    );
    bench.folio.runtime().agent_page_heard(
        leaf,
        &crate::webhost::WebOutcome::PageTool {
            ask,
            answer: Ok(r#"{"kind":"read","read":"t1","elements":[{"element":"e2","role":"button","name":"Post","value":null,"frame":"0","fingerprint":"0|button|button|Post"}],"text":"A page","truncated":false,"url":"https://news.example.org/","title":"News"}"#.to_owned()),
        },
    );
    bench.folio.folio.serve_tools_turn();
    let read = bench.next();
    assert_eq!(read["id"], 1);
    let source = envelope(&read);
    assert!(source.to_string().contains("A page"), "{source}");
    assert!(source.to_string().contains("Post"), "{source}");

    // The first navigation goes out and waits on its own end.
    mcp.call(
        2,
        "browser_navigate",
        &json!({"pane": pane, "url": "https://example.org/a"}),
    );
    bench.serve_until(|app| {
        app.page_tools.navigations_waiting() == 1 || !app.page_tools.pending_refusals().is_empty()
    });
    assert_eq!(
        bench.app().page_tools.pending_refusals(),
        Vec::<&str>::new(),
        "the first navigation went out"
    );
    // A second, while the first is on its way: taken by the host — the pane is the caller's own
    // — refused `busy` when it is carried out after the face's call, nothing asked of the seat,
    // and answered by the tools turn that ends the endpoint's serve.
    mcp.call(
        3,
        "browser_navigate",
        &json!({"pane": pane, "url": "https://example.org/b"}),
    );
    let refused = bench.next();
    assert_eq!(
        bench.app().page_tools.navigations_waiting(),
        1,
        "the first is still on its way, and nothing more was asked of the seat"
    );
    assert!(
        bench.app().page_tools.pending_refusals().is_empty(),
        "handed over once"
    );
    assert_eq!(refused["id"], 3, "the first is still on its way: {refused}");
    assert!(refused.to_string().contains("busy"), "{refused}");
    mcp.close();
    bench.serve_until(|app| app.tool_desk.connections.is_empty());
    let _ = bench.finish();
}

// ── Settings ▸ Agents over the tool face (0.5.0 T-05-AGENTS-PAGE) ────────────────────────────────

/// RED (plant P12) — **the grant door reads the master switch from `settings.json`**: off by
/// default, on once the row stores it, on every decision.
///
/// MUTATION (P12): answer the switch's default — the door never sees it on.
#[test]
fn the_grant_door_reads_the_master_switch_from_settings() {
    use bt_workbench::tool_face::grant_door::DoorFacts;

    let mut bench = Bench::start("master-switch", LogKind::Own);
    let read = |bench: &mut Bench| {
        bench
            .folio
            .folio
            .with_tool_face(|_, _, host| host.signed_in_profiles_always_allowed())
            .expect("the application")
    };
    assert!(!read(&mut bench), "off by default");
    let mut settings = bench.app().settings_store.loaded().clone();
    settings.signed_in_profiles_always_allowed = true;
    bench.app().settings_store.store(settings);
    assert!(read(&mut bench), "the door reads what the row stored");
    let _ = bench.finish();
}

/// RED — **a Revoke pressed on the Agents page reaches the tool face on the turn after it**: the
/// row leaves the table and its key waits for the face; the tools' turn hands it over, and nothing
/// stays owed.
#[test]
fn a_revoke_from_the_page_is_handed_to_the_face_on_the_next_turn() {
    use bt_workbench::grant::{
        AlwaysRecord, ConfigRoot, Generation, GrantKey, OperationClass, ProgramName, ResourceId,
        ResourceKind,
    };

    let mut bench = Bench::start("page-revoke", LogKind::Own);
    let key = GrantKey {
        program: ProgramName::recognised(crate::attention_map::CODEX).expect("a program"),
        root: ConfigRoot::resolved("C:/Users/someone/.codex").expect("a root"),
        resource: ResourceId::new(ResourceKind::Profile, "p1").expect("an id"),
        class: OperationClass::Read,
    };
    assert!(bench.app().grant_store.record_always(
        &AlwaysRecord {
            key: key.clone(),
            generation: Generation::new(1),
        },
        1,
    ));
    assert!(crate::runtime::agents_rows::revoke_from_the_page(
        &mut bench.app().grant_store,
        &key
    ));
    assert_eq!(bench.app().grant_store.withdrawn_grants(), [key]);
    bench.folio.folio.serve_tools_turn();
    assert!(
        bench.app().grant_store.withdrawn_grants().is_empty(),
        "the face was handed the revoke"
    );
    let _ = bench.finish();
}
