//! `folio mcp` over in-memory standard input and output (MCN §11, "the environment" and "the wire"):
//! the three environments, Folio not running, and a fake Folio on a real tool endpoint in this
//! process — the credential in the hello, answers out of order, a change, a cancel, a refusal, a
//! Folio that stops mid-call — with no byte on standard output that is not a whole message, and
//! neither the credential nor the endpoint's name in any of them.

use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::Duration;

use serde_json::{Value, json};

use super::*;

/// The bound the fake Folio's endpoint is retired within; its listener lets go in milliseconds.
const RETIRE_BOUND: Duration = Duration::from_secs(10);

/// The credential every present environment here is given: it must never be seen again.
const SECRET: &str = "cred-0123456789abcdef-never-said";

/// **A world that counts its connects**. `absent` makes every connect find nothing listening;
/// otherwise it is the product's connect — held, when `gate` is given, until the test lets the
/// first one go (saying on the gate's first half that it is held), and with each frame's write
/// bounded by `send_within` when one is given.
struct Counted {
    connects: AtomicUsize,
    absent: bool,
    gate: Mutex<Option<(std::sync::mpsc::Sender<()>, Receiver<()>)>>,
    send_within: Option<Duration>,
}

impl Counted {
    fn new(absent: bool) -> Arc<Self> {
        Arc::new(Self {
            connects: AtomicUsize::new(0),
            absent,
            gate: Mutex::new(None),
            send_within: None,
        })
    }

    /// A world whose first connect says it is held on `entered`, then waits until `gate` says go.
    fn held_until(entered: std::sync::mpsc::Sender<()>, gate: Receiver<()>) -> Arc<Self> {
        Arc::new(Self {
            connects: AtomicUsize::new(0),
            absent: false,
            gate: Mutex::new(Some((entered, gate))),
            send_within: None,
        })
    }

    /// A world whose links give each frame's write `within`.
    fn sending_within(within: Duration) -> Arc<Self> {
        Arc::new(Self {
            connects: AtomicUsize::new(0),
            absent: false,
            gate: Mutex::new(None),
            send_within: Some(within),
        })
    }

    fn connects(&self) -> usize {
        self.connects.load(Ordering::SeqCst)
    }
}

impl ToolsWorld for Counted {
    fn connect(
        &self,
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
    ) -> Result<ToolLink, ToolLinkFault> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        if self.absent {
            return Err(ToolLinkFault::Absent);
        }
        let gate = self
            .gate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
        if let Some((entered, gate)) = gate {
            entered.send(()).expect("the test hears the connect held");
            gate.recv().expect("the test lets the connect go");
        }
        let link = ToolLink::connect(worker, endpoint, hello)?;
        Ok(match self.send_within {
            Some(within) => link.sending_within(within),
            None => link,
        })
    }
}

/// **A thread of the thread door's**, so its body holds the worker's context the link's calls
/// take.
fn worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> JoinHandle<T> {
    bt_platform::spawn_at_priority("mcp-test", bt_platform::ThreadPriority::Normal, body)
        .expect("the test's worker starts")
}

/// One `folio mcp` session: the client's two ends and the server's thread. Standard output is
/// read whole, line by line, on a thread of its own; every wait is for a message or the end of a
/// stream, never a span of time. Every line read is kept for the secrecy check.
struct Session {
    input: Option<std::io::PipeWriter>,
    output: Receiver<String>,
    seen: Vec<String>,
    served: Option<JoinHandle<io::Result<()>>>,
}

impl Session {
    fn start(environment: ToolsEnvironment, world: Arc<Counted>) -> Self {
        let (input_read, input) = std::io::pipe().expect("a pipe for standard input");
        let (output, output_write) = std::io::pipe().expect("a pipe for standard output");
        let served = worker(move |worker| {
            serve_tools(
                worker,
                environment,
                BufReader::new(input_read),
                output_write,
                world,
            )
        });
        let (lines, output_lines) = channel();
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            loop {
                let mut line = String::new();
                match output.read_line(&mut line) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {
                        if lines.send(line).is_err() {
                            return;
                        }
                    }
                }
            }
        });
        Self {
            input: Some(input),
            output: output_lines,
            seen: Vec::new(),
            served: Some(served),
        }
    }

    fn send(&mut self, message: &Value) {
        let input = self.input.as_mut().expect("standard input is open");
        input
            .write_all(format!("{message}\n").as_bytes())
            .expect("the line is written");
    }

    /// The next message on standard output; every line must be one whole JSON-RPC message.
    fn next(&mut self) -> Value {
        let line = self.output.recv().expect("a message on standard output");
        let value = whole_message(&line);
        self.seen.push(line);
        value
    }

    /// `initialize` and `notifications/initialized`; the `initialize` result.
    fn initialize(&mut self) -> Value {
        self.send(&json!({
            "jsonrpc": "2.0", "id": 0, "method": "initialize",
            "params": {"protocolVersion": "2025-06-18", "capabilities": {},
                       "clientInfo": {"name": "t", "version": "1"}}
        }));
        let answer = self.next();
        assert_eq!(answer["id"], 0);
        self.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        answer["result"].clone()
    }

    fn call(&mut self, id: u64, name: &str) {
        self.send(&json!({
            "jsonrpc": "2.0", "id": id, "method": "tools/call",
            "params": {"name": name, "arguments": {"n": id}}
        }));
    }

    fn list(&mut self, id: u64) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": "tools/list"}));
    }

    fn cancel(&mut self, id: u64) {
        self.send(&json!({
            "jsonrpc": "2.0", "method": "notifications/cancelled",
            "params": {"requestId": id}
        }));
    }

    /// A `ping`, answered: proof the loop goes on, and that nothing was written before its answer.
    fn ping(&mut self, id: u64) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": "ping"}));
        let pong = self.next();
        assert_eq!(pong["id"], id, "the next message is the ping's answer");
        assert_eq!(pong["result"], json!({}));
    }

    /// Close standard input; the server ends cleanly and writes nothing more. Every line it wrote
    /// is returned for the secrecy check.
    fn finish(mut self) -> Vec<String> {
        drop(self.input.take());
        self.served
            .take()
            .expect("the server runs")
            .join()
            .expect("the server returns")
            .expect("the session ends cleanly");
        while let Ok(line) = self.output.recv() {
            whole_message(&line);
            self.seen.push(line);
        }
        self.seen
    }
}

/// One line of standard output: it ends with its break and is one whole JSON-RPC 2.0 message.
fn whole_message(line: &str) -> Value {
    assert!(line.ends_with('\n'), "{line:?} ends with its line break");
    let value: Value = serde_json::from_str(line.trim_end_matches('\n'))
        .unwrap_or_else(|_| panic!("{line:?} is a whole JSON message"));
    assert_eq!(value["jsonrpc"], "2.0", "{line:?} is JSON-RPC 2.0");
    value
}

/// An error answer's reason word, after checking it is the fault's code and sentence.
fn assert_fault(answer: &Value, id: u64, fault: &ToolsFault) {
    assert_eq!(answer["id"], id);
    assert_eq!(answer["error"]["code"], fault.code(), "{answer}");
    assert_eq!(answer["error"]["message"], fault.sentence(), "{answer}");
    assert_eq!(answer["error"]["data"]["reason"], fault.word(), "{answer}");
}

/// Neither the credential nor `endpoint` appears in anything written.
fn assert_nothing_secret(lines: &[String], endpoint: &str) {
    for line in lines {
        assert!(!line.contains(SECRET), "{line:?} carries the credential");
        assert!(
            endpoint.is_empty() || !line.contains(endpoint),
            "{line:?} carries the endpoint's name"
        );
    }
}

fn present(endpoint: &str) -> ToolsEnvironment {
    environment_of(Some(SECRET.into()), Some(endpoint.into()))
}

/// **The environment is the two variables and nothing else**: neither is outside a pane, one is
/// that one missing (an empty value is a missing one), both is the endpoint and the credential —
/// whose `Debug` says nothing of it.
#[test]
fn the_environment_is_the_two_variables_and_a_missing_one_is_never_guessed() {
    assert_eq!(environment_of(None, None), ToolsEnvironment::Outside);
    assert_eq!(
        environment_of(Some("".into()), Some("".into())),
        ToolsEnvironment::Outside
    );
    assert_eq!(
        environment_of(Some(SECRET.into()), None),
        ToolsEnvironment::Missing(TOOL_PIPE_VARIABLE)
    );
    assert_eq!(
        environment_of(Some(SECRET.into()), Some("".into())),
        ToolsEnvironment::Missing(TOOL_PIPE_VARIABLE)
    );
    assert_eq!(
        environment_of(None, Some("an-endpoint".into())),
        ToolsEnvironment::Missing(TOOL_CAP_VARIABLE)
    );
    let both = present("an-endpoint");
    let ToolsEnvironment::Present { endpoint, .. } = &both else {
        panic!("both variables are present");
    };
    assert_eq!(endpoint, "an-endpoint");
    assert!(!format!("{both:?}").contains(SECRET), "{both:?}");
}

/// **Outside a pane**: `initialize` succeeds with the one line, the list is empty, a call is
/// refused with that line, the loop goes on, and nothing is ever connected to.
#[test]
fn outside_a_pane_initialize_succeeds_with_no_tools_and_one_line() {
    let world = Counted::new(false);
    let mut session = Session::start(ToolsEnvironment::Outside, Arc::clone(&world));
    let result = session.initialize();
    assert_eq!(result["instructions"], ToolsFault::OutsidePane.sentence());
    assert_eq!(result["capabilities"]["tools"]["listChanged"], true);
    assert_eq!(result["serverInfo"]["name"], "folio");
    session.list(1);
    assert_eq!(session.next()["result"], json!({"tools": []}));
    session.call(2, "pane_list");
    assert_fault(&session.next(), 2, &ToolsFault::OutsidePane);
    session.ping(3);
    session.finish();
    assert_eq!(world.connects(), 0);
}

/// **One variable missing**: the line names that variable and the entry that must pass it; the
/// list is empty; a call is refused with the same sentence; no endpoint is guessed or connected.
#[test]
fn one_variable_missing_is_named_and_nothing_is_connected() {
    for (environment, missing) in [
        (
            environment_of(Some(SECRET.into()), None),
            TOOL_PIPE_VARIABLE,
        ),
        (
            environment_of(None, Some("an-endpoint".into())),
            TOOL_CAP_VARIABLE,
        ),
    ] {
        let world = Counted::new(false);
        let mut session = Session::start(environment, Arc::clone(&world));
        let fault = ToolsFault::VariableMissing(missing);
        let result = session.initialize();
        let instructions = result["instructions"]
            .as_str()
            .expect("an instructions line");
        assert_eq!(instructions, fault.sentence());
        assert!(instructions.contains(missing), "{instructions}");
        assert!(!instructions.contains('\n'), "one line");
        session.list(1);
        assert_eq!(session.next()["result"], json!({"tools": []}));
        session.call(2, "pane_list");
        assert_fault(&session.next(), 2, &fault);
        let lines = session.finish();
        assert_eq!(world.connects(), 0, "{missing} missing: nothing connected");
        assert_nothing_secret(&lines, "an-endpoint");
    }
}

/// **Folio not running**: every request that needs Folio is a structured error of its own, one
/// connect each and never a retry or a start; `initialize` and `ping` are answered regardless.
#[test]
fn folio_not_running_is_an_error_per_call_and_the_loop_goes_on() {
    let world = Counted::new(true);
    let mut session = Session::start(present("an-endpoint"), Arc::clone(&world));
    let result = session.initialize();
    assert!(result.get("instructions").is_none());
    for id in 1..=3 {
        session.call(id, "pane_list");
        assert_fault(&session.next(), id, &ToolsFault::FolioNotRunning);
    }
    session.list(4);
    assert_fault(&session.next(), 4, &ToolsFault::FolioNotRunning);
    session.ping(5);
    let lines = session.finish();
    assert_eq!(world.connects(), 4, "one connect per request, nothing more");
    assert_nothing_secret(&lines, "an-endpoint");
}

/// **How each failed connection is told**, and a refusal's word only when it is the face's.
#[test]
fn each_failed_connection_is_told_as_what_it_was() {
    assert_eq!(
        ToolsFault::of_link(ToolLinkFault::NotAnEndpoint),
        ToolsFault::EndpointNotFolio
    );
    assert_eq!(
        ToolsFault::of_link(ToolLinkFault::NotFolio),
        ToolsFault::EndpointNotFolio
    );
    assert_eq!(
        ToolsFault::of_link(ToolLinkFault::Absent),
        ToolsFault::FolioNotRunning
    );
    assert_eq!(
        ToolsFault::of_link(ToolLinkFault::NoAnswer),
        ToolsFault::NoAnswer
    );
    for word in HELLO_REFUSALS {
        assert_eq!(
            ToolsFault::of_link(ToolLinkFault::Refused(word.to_owned())),
            ToolsFault::CredentialRefused(word.to_owned())
        );
    }
    assert_eq!(
        ToolsFault::of_link(ToolLinkFault::Refused(format!("{SECRET} or anything else"))),
        ToolsFault::CredentialRefused("refused".to_owned())
    );
}

/// **`folio mcp` is recognised before the flag grammar, and takes no argument.**
#[test]
fn the_verb_is_recognised_alone_and_takes_no_argument() {
    let line = |words: &[&str]| crate::cli::mcp(words.iter().map(OsString::from));
    assert_eq!(line(&["mcp"]), Some(Ok(())));
    assert_eq!(
        line(&["mcp", "--x"]),
        Some(Err(crate::cli::McpFault::ExtraArgument))
    );
    assert_eq!(line(&[]), None);
    assert_eq!(line(&["--cwd", "mcp"]), None);
    assert_eq!(line(&["attention", "mcp"]), None);
}

/// RED (T-05-MCP-SERVER fix round, review finding 4) — **an argument is refused with one constant
/// line that never says it**: whatever a wrapper put after the verb — here a credential and an
/// endpoint, with a line break between them — the run's refusal is the one line and exit 2, the
/// path `run_verb` takes before it serves.
///
/// MUTATION: say the argument back in the refusal and the credential reaches standard error.
#[test]
fn an_argument_is_refused_with_one_constant_line_that_never_says_it() {
    let endpoint = "an-endpoint-marker";
    let given = [
        OsString::from("mcp"),
        OsString::from(format!("{SECRET}\n{TOOL_PIPE_VARIABLE}={endpoint}")),
    ];
    let mut said = Vec::new();
    let code = refusal(
        crate::cli::mcp(given).expect("the verb is recognised"),
        |line| said.extend_from_slice(line),
    );
    assert_eq!(code, Some(2));
    let said = String::from_utf8(said).expect("the line is text");
    assert_eq!(said, NO_ARGUMENTS_LINE);
    assert_eq!(said.matches('\n').count(), 1, "one line: {said:?}");
    assert!(said.ends_with('\n'), "{said:?}");
    assert!(!said.contains(SECRET), "{said:?} carries the credential");
    assert!(!said.contains(endpoint), "{said:?} carries the endpoint");
    assert_eq!(
        refusal(Ok(()), |_| panic!("a well-formed line is not refused")),
        None
    );
}

/// **A fake Folio on a real tool endpoint, in this process**: every link it is handed, each read
/// on a thread of its own.
mod against_an_endpoint {
    use bt_platform::tool_pipe::ToolPipe;

    use super::*;

    /// `body` on a worker, its panic the test's.
    fn on_a_worker(body: impl FnOnce(&WorkerCtx) + Send + 'static) {
        worker(body).join().expect("the test's worker");
    }

    struct FakeFolio {
        pipe: ToolPipe,
        links: Receiver<Arc<ToolLink>>,
    }

    /// One connection Folio holds: the link and everything heard on it, the end as `None`.
    struct Held {
        link: Arc<ToolLink>,
        heard: Receiver<Option<ToolHeard>>,
    }

    impl FakeFolio {
        fn start(ctx: &WorkerCtx, tag: &str) -> Self {
            let directory = bt_testpath::temp_path(&format!("bt-app-mcp-{tag}"));
            std::fs::create_dir_all(&directory).expect("the scratch directory is made");
            let (to_test, links) = channel();
            let to_test = Mutex::new(to_test);
            let pipe = ToolPipe::start(ctx, &directory, move |link| {
                let _ = to_test
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .send(Arc::new(link));
            })
            .expect("the fake Folio's endpoint opens");
            Self { pipe, links }
        }

        fn name(&self) -> String {
            self.pipe.name().to_owned()
        }

        /// The next connection: its hello must carry the wire's version and the credential, and
        /// is answered with `answer` (`refused` with `word`).
        fn accept(&self, ctx: &WorkerCtx, answer: ToolFrameKind, word: &str) -> Held {
            let link = self.links.recv().expect("a connection arrives");
            let (heard_tx, heard) = channel();
            let reading = Arc::clone(&link);
            worker(move |ctx| {
                loop {
                    match reading.receive(ctx) {
                        Ok(frame) => {
                            if heard_tx.send(Some(frame)).is_err() {
                                return;
                            }
                        }
                        Err(_) => {
                            let _ = heard_tx.send(None);
                            return;
                        }
                    }
                }
            });
            let held = Held { link, heard };
            let hello = held.frame();
            assert_eq!(hello.kind, ToolFrameKind::Hello);
            let said: Value = serde_json::from_slice(&hello.body).expect("the hello is JSON");
            assert_eq!(said, json!({"wire": 1, "credential": SECRET}));
            held.link
                .send(ctx, &ToolFrame::new(answer, 0, word.as_bytes().to_vec()))
                .expect("the hello is answered");
            held
        }

        /// The next connection, its hello welcomed, and **no reader**: what it hears is read
        /// only when the test asks, so a frame bigger than the transport holds is never taken.
        fn accept_unread(&self, ctx: &WorkerCtx) -> Arc<ToolLink> {
            let link = self.links.recv().expect("a connection arrives");
            match link.receive(ctx).expect("the hello arrives") {
                ToolHeard::Frame(hello) => assert_eq!(hello.kind, ToolFrameKind::Hello),
                other => panic!("a hello, not {other:?}"),
            }
            link.send(ctx, &ToolFrame::new(ToolFrameKind::Welcome, 0, Vec::new()))
                .expect("the hello is answered");
            link
        }

        fn retire(self, ctx: &WorkerCtx) {
            assert!(self.pipe.retire_within(ctx, RETIRE_BOUND));
        }
    }

    impl Held {
        fn frame(&self) -> ToolFrame {
            match self.heard.recv().expect("Folio hears something") {
                Some(ToolHeard::Frame(frame)) => frame,
                other => panic!("a whole frame, not {other:?}"),
            }
        }

        fn answer(&self, ctx: &WorkerCtx, request: u64, body: &Value) {
            self.link
                .send(
                    ctx,
                    &ToolFrame::new(
                        ToolFrameKind::Answered,
                        request,
                        body.to_string().into_bytes(),
                    ),
                )
                .expect("the answer is written");
        }
    }

    /// **One connection carries the session**: the credential arrives once, in the hello; calls in
    /// flight are answered in Folio's order, each under its own MCP id; a list, a relayed error and
    /// a change each reach the client as what they are; one connect for all of it.
    #[test]
    fn calls_on_one_connection_are_answered_by_their_own_ids_in_folios_order() {
        on_a_worker(|ctx| {
            let folio = FakeFolio::start(ctx, "order");
            let name = folio.name();
            let world = Counted::new(false);
            let mut session = Session::start(present(&name), Arc::clone(&world));
            session.initialize();
            session.call(11, "first");
            let held = folio.accept(ctx, ToolFrameKind::Welcome, "");
            session.call(12, "second");
            let first = held.frame();
            let second = held.frame();
            assert_eq!(first.kind, ToolFrameKind::Call);
            assert_eq!(
                serde_json::from_slice::<Value>(&first.body).expect("a call body"),
                json!({"name": "first", "arguments": {"n": 11}})
            );
            assert_ne!(
                first.request, second.request,
                "request ids are unique on the link"
            );
            held.answer(
                ctx,
                second.request,
                &json!({"result": {"content": [], "said": "second"}}),
            );
            held.answer(
                ctx,
                first.request,
                &json!({"result": {"content": [], "said": "first"}}),
            );
            let answered = session.next();
            assert_eq!(answered["id"], 12);
            assert_eq!(answered["result"]["said"], "second");
            let answered = session.next();
            assert_eq!(answered["id"], 11);
            assert_eq!(answered["result"]["said"], "first");

            session.list(13);
            let list = held.frame();
            assert_eq!(list.kind, ToolFrameKind::List);
            held.link
                .send(
                    ctx,
                    &ToolFrame::new(
                        ToolFrameKind::Listed,
                        list.request,
                        json!({"result": {"tools": [{"name": "pane_list"}]}})
                            .to_string()
                            .into_bytes(),
                    ),
                )
                .expect("the list is written");
            let listed = session.next();
            assert_eq!(listed["id"], 13);
            assert_eq!(listed["result"]["tools"][0]["name"], "pane_list");

            session.call(14, "refused_by_folio");
            let call = held.frame();
            held.answer(
                ctx,
                call.request,
                &json!({"error": {"code": -32_010, "message": "Not allowed.", "data": {"reason": "denied"}}}),
            );
            let refused = session.next();
            assert_eq!(refused["id"], 14);
            assert_eq!(refused["error"]["code"], -32_010);
            assert_eq!(refused["error"]["data"]["reason"], "denied");

            held.link
                .send(ctx, &ToolFrame::new(ToolFrameKind::Changed, 0, Vec::new()))
                .expect("the change is written");
            let changed = session.next();
            assert_eq!(changed["method"], "notifications/tools/list_changed");
            assert!(changed.get("id").is_none());

            session.ping(15);
            let lines = session.finish();
            assert_eq!(
                held.heard.recv().expect("the end is heard"),
                None,
                "the session's end closes the link"
            );
            assert_eq!(world.connects(), 1);
            assert_nothing_secret(&lines, &name);
            folio.retire(ctx);
        });
    }

    /// **A cancelled call reaches Folio as a cancel under its request id**, and Folio's late
    /// answer to it is never written.
    #[test]
    fn a_cancel_reaches_folio_and_a_late_answer_is_not_written() {
        on_a_worker(|ctx| {
            let folio = FakeFolio::start(ctx, "cancel");
            let name = folio.name();
            let mut session = Session::start(present(&name), Counted::new(false));
            session.initialize();
            session.call(21, "slow");
            let held = folio.accept(ctx, ToolFrameKind::Welcome, "");
            let call = held.frame();
            session.send(&json!({
                "jsonrpc": "2.0", "method": "notifications/cancelled",
                "params": {"requestId": 21, "reason": "the person pressed Esc"}
            }));
            let cancel = held.frame();
            assert_eq!(
                (cancel.kind, cancel.request),
                (ToolFrameKind::Cancel, call.request)
            );
            held.answer(ctx, call.request, &json!({"result": {"content": []}}));
            session.ping(22);
            let lines = session.finish();
            assert_nothing_secret(&lines, &name);
            folio.retire(ctx);
        });
    }

    /// **A Folio that stops mid-call**: the call waiting is answered that its outcome is unknown;
    /// the next request connects again.
    #[test]
    fn folio_stopping_mid_call_is_told_and_the_next_call_connects_again() {
        on_a_worker(|ctx| {
            let folio = FakeFolio::start(ctx, "gone");
            let name = folio.name();
            let world = Counted::new(false);
            let mut session = Session::start(present(&name), Arc::clone(&world));
            session.initialize();
            session.call(31, "waits");
            let held = folio.accept(ctx, ToolFrameKind::Welcome, "");
            let _call = held.frame();
            held.link.close(ctx);
            // Folio's end of the connection goes with its last holder.
            drop(held);
            assert_fault(&session.next(), 31, &ToolsFault::FolioGone);
            session.call(32, "again");
            let again = folio.accept(ctx, ToolFrameKind::Welcome, "");
            let call = again.frame();
            again.answer(
                ctx,
                call.request,
                &json!({"result": {"content": [], "said": "again"}}),
            );
            let answered = session.next();
            assert_eq!(answered["id"], 32);
            assert_eq!(answered["result"]["said"], "again");
            let lines = session.finish();
            assert_eq!(world.connects(), 2);
            assert_nothing_secret(&lines, &name);
            folio.retire(ctx);
        });
    }

    /// The bound a test's link gives each frame's write: the product's is ten seconds.
    const SHORT_SEND: Duration = Duration::from_millis(300);

    /// RED (T-05-MCP-SERVER fix round, review finding 1) — **a write that breaks the link settles
    /// every request on it, and the next request connects again**: Folio takes a small call, then
    /// reads nothing, so a call bigger than the transport holds is written in part and runs out of
    /// its bound. Both calls are answered that Folio did not answer, the broken link is closed —
    /// Folio hears the small call, then whatever part of the big one was written, then the end —
    /// and the next request goes whole on a new connection, never after the cut frame.
    ///
    /// MUTATION: answer only the failed request, as Folio gone, and keep the link, and the first
    /// answer is `folio_gone`.
    #[test]
    fn a_write_that_breaks_the_link_settles_every_request_on_it_and_the_next_connects_again() {
        on_a_worker(|ctx| {
            let folio = FakeFolio::start(ctx, "broken");
            let name = folio.name();
            let world = Counted::sending_within(SHORT_SEND);
            let mut session = Session::start(present(&name), Arc::clone(&world));
            session.initialize();
            session.call(61, "small");
            let stalled = folio.accept_unread(ctx);
            match stalled.receive(ctx).expect("the small call arrives") {
                ToolHeard::Frame(call) => assert_eq!(call.kind, ToolFrameKind::Call),
                other => panic!("a call, not {other:?}"),
            }
            session.send(&json!({
                "jsonrpc": "2.0", "id": 62, "method": "tools/call",
                "params": {"name": "big", "arguments": {"text": "x".repeat(3 * 1024 * 1024)}}
            }));
            let first = session.next();
            assert_eq!(first["error"]["data"]["reason"], "no_answer", "{first}");
            let mut answers = [first, session.next()];
            answers.sort_by_key(|answer| answer["id"].as_u64());
            assert_fault(&answers[0], 61, &ToolsFault::NoAnswer);
            assert_fault(&answers[1], 62, &ToolsFault::NoAnswer);
            // Folio's end: the rest of what was written, then the end — never a later request.
            loop {
                match stalled.receive(ctx) {
                    Ok(ToolHeard::Frame(frame)) => assert_eq!(frame.kind, ToolFrameKind::Call),
                    Ok(_) => {}
                    Err(_) => break,
                }
            }
            session.list(63);
            let again = folio.accept(ctx, ToolFrameKind::Welcome, "");
            let list = again.frame();
            assert_eq!(
                (list.kind, list.body.as_slice()),
                (ToolFrameKind::List, &b"{}"[..])
            );
            again
                .link
                .send(
                    ctx,
                    &ToolFrame::new(
                        ToolFrameKind::Listed,
                        list.request,
                        json!({"result": {"tools": []}}).to_string().into_bytes(),
                    ),
                )
                .expect("the list is written");
            let listed = session.next();
            assert_eq!(listed["id"], 63);
            assert_eq!(listed["result"], json!({"tools": []}));
            let lines = session.finish();
            assert_eq!(world.connects(), 2);
            assert_nothing_secret(&lines, &name);
            folio.retire(ctx);
        });
    }

    /// RED (T-05-MCP-SERVER fix round 2, review finding 1) — **a request that finds its link
    /// ended goes on a new connection, and the ended link was closed by its reader.** Folio takes
    /// a call and stops talking without answering: on a Unix socket it shuts its writing half and
    /// still reads; a pipe has no half to shut, so it hangs up. The link's reader hears the end
    /// and closes the link before it answers anything, so Folio — on the socket, still reading —
    /// hears the connection end with nothing more on it; the call is answered that Folio is gone.
    /// The next call finds the ended link refuses it and goes whole on a second connection, where
    /// Folio answers.
    ///
    /// MUTATION: register a request without asking whether its link has ended, and the next call
    /// is written on the closed link and answered that Folio is gone.
    #[test]
    fn a_request_after_its_link_ended_goes_on_a_new_connection_and_the_ended_link_was_closed() {
        on_a_worker(|ctx| {
            let folio = FakeFolio::start(ctx, "ended");
            let name = folio.name();
            let world = Counted::new(false);
            let mut session = Session::start(present(&name), Arc::clone(&world));
            session.initialize();
            session.call(51, "unanswered");
            let ended = folio.accept(ctx, ToolFrameKind::Welcome, "");
            assert_eq!(ended.frame().kind, ToolFrameKind::Call);
            ended.link.stop_sending(ctx);
            assert_eq!(
                ended.heard.recv().expect("Folio hears the end"),
                None,
                "the link ends with nothing more written on it"
            );
            // The pipe's end goes with its last holder.
            drop(ended);
            assert_fault(&session.next(), 51, &ToolsFault::FolioGone);
            session.call(52, "again");
            // Folio's side of the second connection, on a thread of its own: a request written
            // on the ended link would never arrive there, and its answer is the test's to read.
            let second = worker(move |ctx| {
                let again = folio.accept(ctx, ToolFrameKind::Welcome, "");
                let call = again.frame();
                again.answer(
                    ctx,
                    call.request,
                    &json!({"result": {"content": [], "said": "again"}}),
                );
                (folio, again)
            });
            let answered = session.next();
            assert_eq!(answered["id"], 52);
            assert_eq!(answered["result"]["said"], "again", "{answered}");
            let (folio, again) = second.join().expect("Folio's second connection");
            let lines = session.finish();
            assert_eq!(world.connects(), 2);
            assert_nothing_secret(&lines, &name);
            drop(again);
            folio.retire(ctx);
        });
    }

    /// RED (T-05-MCP-SERVER fix round, review finding 3) — **requests cancelled while the link's
    /// worker is held keep their room, and none of them is sent**: with the worker held in its
    /// connect for the first request (cancelled only once it is held there), request and
    /// cancellation pairs past the bound are refused at once — the work
    /// queued for the worker stays bounded — and once the worker is let go Folio hears the hello
    /// and then the session's end: not one call, not one cancel.
    ///
    /// MUTATION: give a request's room back at its cancellation and the requests past the bound
    /// are queued instead of refused; send an `Ask` without asking whether it is still wanted and
    /// Folio hears the cancelled calls.
    #[test]
    fn requests_cancelled_behind_a_held_worker_keep_their_room_and_none_is_sent() {
        on_a_worker(|ctx| {
            let folio = FakeFolio::start(ctx, "queued");
            let name = folio.name();
            let (release, gate) = channel();
            let (entered, held_in_connect) = channel();
            let world = Counted::held_until(entered, gate);
            let mut session = Session::start(present(&name), Arc::clone(&world));
            session.initialize();
            let bound = bt_mcp::MAX_IN_FLIGHT as u64;
            session.call(1, "cancelled");
            held_in_connect
                .recv()
                .expect("the worker is held in its connect");
            session.cancel(1);
            for id in 2..=bound + 8 {
                session.call(id, "cancelled");
                session.cancel(id);
            }
            session.send(&json!({"jsonrpc": "2.0", "id": bound + 9, "method": "ping"}));
            for id in bound + 1..=bound + 8 {
                let refused = session.next();
                assert_eq!(
                    refused["id"], id,
                    "refused before the ping's answer: {refused}"
                );
                assert_eq!(refused["error"]["data"]["reason"], "too_many_in_flight");
            }
            assert_eq!(session.next()["id"], bound + 9, "then the ping's answer");
            release.send(()).expect("the worker is let go");
            let held = folio.accept(ctx, ToolFrameKind::Welcome, "");
            let lines = session.finish();
            assert_eq!(
                held.heard.recv().expect("Folio hears the end"),
                None,
                "Folio heard no cancelled call and no cancel"
            );
            assert_eq!(world.connects(), 1);
            assert_nothing_secret(&lines, &name);
            folio.retire(ctx);
        });
    }

    /// **A refused credential is said with the face's word**, any other word as `refused`; each
    /// request after a refusal asks again.
    #[test]
    fn a_refused_credential_is_said_with_the_faces_word() {
        on_a_worker(|ctx| {
            let folio = FakeFolio::start(ctx, "refused");
            let name = folio.name();
            let world = Counted::new(false);
            let mut session = Session::start(present(&name), Arc::clone(&world));
            session.initialize();
            session.call(41, "x");
            let _first = folio.accept(ctx, ToolFrameKind::Refused, "unknown_credential");
            assert_fault(
                &session.next(),
                41,
                &ToolsFault::CredentialRefused("unknown_credential".to_owned()),
            );
            session.call(42, "x");
            let _second = folio.accept(ctx, ToolFrameKind::Refused, "something_else");
            let answer = session.next();
            assert_fault(
                &answer,
                42,
                &ToolsFault::CredentialRefused("refused".to_owned()),
            );
            assert!(!answer.to_string().contains("something_else"));
            let lines = session.finish();
            assert_eq!(world.connects(), 2);
            assert_nothing_secret(&lines, &name);
            folio.retire(ctx);
        });
    }
}
