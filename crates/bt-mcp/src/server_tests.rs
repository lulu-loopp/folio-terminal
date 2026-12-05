//! The loop driven over real in-memory pipes (`std::io::pipe`), a fake backend whose answers the
//! test releases in any order it likes, and the writer on a plain thread (MCN §11, "the wire").

use std::io::{BufRead, BufReader, Write};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::JoinHandle;

use serde_json::{Value, json};

use super::*;

/// What the fake backend was handed.
enum Heard {
    Attached(McpNotifier),
    Ask(McpCallKey, ToolsAsk, McpReply),
    Cancel(McpCallKey),
    Ended,
}

/// A backend that answers nothing itself: it passes everything to the test.
struct Fake {
    to_test: Mutex<Sender<Heard>>,
}

impl Fake {
    fn tell(&self, heard: Heard) {
        let _ = self
            .to_test
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(heard);
    }
}

impl McpBackend for Fake {
    fn attach(&self, notifier: McpNotifier) {
        self.tell(Heard::Attached(notifier));
    }
    fn ask(&self, key: McpCallKey, ask: ToolsAsk, reply: McpReply) {
        self.tell(Heard::Ask(key, ask, reply));
    }
    fn cancel(&self, key: McpCallKey) {
        self.tell(Heard::Cancel(key));
    }
    fn ended(&self) {
        self.tell(Heard::Ended);
    }
}

/// Plain threads: a test is not the product, whose threads come from the thread door.
struct PlainThreads;

impl McpSpawn for PlainThreads {
    fn spawn(&self, name: &'static str, body: Box<dyn FnOnce() + Send>) -> io::Result<()> {
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(body)
            .map(drop)
    }
}

/// One session under test: the client's two ends, what the backend heard, and the loop's thread.
/// Standard output is read on a thread of its own, line by line; every wait is for a message the
/// loop sends or for the end of a stream, never for a span of time (a loop that stopped answering
/// is the test watchdog's to report).
struct Harness {
    input: Option<std::io::PipeWriter>,
    output: Receiver<String>,
    heard: Receiver<Heard>,
    served: Option<JoinHandle<io::Result<()>>>,
}

impl Harness {
    fn start(instructions: Option<&str>) -> Self {
        let (input_read, input) = std::io::pipe().expect("a pipe for standard input");
        let (output, output_write) = std::io::pipe().expect("a pipe for standard output");
        let (to_test, heard) = channel();
        let info = McpServerInfo {
            name: "folio",
            version: "0.0.0-test",
            instructions: instructions.map(str::to_owned),
        };
        let served = std::thread::spawn(move || {
            let backend = Fake {
                to_test: Mutex::new(to_test),
            };
            // The test's own thread, lent the worker's context the product's reader has.
            let worker = bt_effects::admission::lend_worker("mcp-test-reader");
            serve_mcp(
                &worker,
                BufReader::new(input_read),
                output_write,
                info,
                &backend,
                &PlainThreads,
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
            heard,
            served: Some(served),
        }
    }

    fn send(&mut self, line: &str) {
        let input = self.input.as_mut().expect("standard input is open");
        input
            .write_all(line.as_bytes())
            .expect("the line is written");
        input.write_all(b"\n").expect("the break is written");
    }

    fn send_bytes(&mut self, bytes: &[u8]) {
        let input = self.input.as_mut().expect("standard input is open");
        input.write_all(bytes).expect("the bytes are written");
    }

    /// The next message on standard output, parsed — every line must be one whole message.
    fn next(&mut self) -> Value {
        let line = self.output.recv().expect("a message on standard output");
        whole_message(&line)
    }

    fn heard(&self) -> Heard {
        self.heard.recv().expect("the backend was handed something")
    }

    fn ask(&self) -> (McpCallKey, ToolsAsk, McpReply) {
        match self.heard() {
            Heard::Ask(key, ask, reply) => (key, ask, reply),
            _ => panic!("the backend was handed a request"),
        }
    }

    fn initialize(&mut self) {
        self.send(r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#);
        let answer = self.next();
        assert_eq!(answer["id"], 0);
        self.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
        assert!(matches!(self.heard(), Heard::Attached(_)));
    }

    /// Close standard input and collect every line written after it, until standard output ends.
    fn finish(mut self) -> Vec<Value> {
        drop(self.input.take());
        self.served
            .take()
            .expect("the loop runs")
            .join()
            .expect("the loop returns")
            .expect("the loop ends cleanly");
        let mut rest = Vec::new();
        while let Ok(line) = self.output.recv() {
            rest.push(whole_message(&line));
        }
        rest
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

/// **`initialize`, `tools/list` and `tools/call` round trips**: the version, the capability with
/// `listChanged`, the server's name, its instructions line; each request reaches the backend as
/// what it asked, and its answer reaches the client under its id.
#[test]
fn initialize_list_and_call_round_trip() {
    let mut harness = Harness::start(Some("One line of instructions."));
    harness.send(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#);
    let answer = harness.next();
    assert_eq!(answer["id"], 1);
    assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(
        answer["result"]["capabilities"]["tools"]["listChanged"],
        true
    );
    assert_eq!(answer["result"]["serverInfo"]["name"], "folio");
    assert_eq!(
        answer["result"]["instructions"],
        "One line of instructions."
    );
    harness.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert!(matches!(harness.heard(), Heard::Attached(_)));

    harness.send(r#"{"jsonrpc":"2.0","id":"list-1","method":"tools/list"}"#);
    let (_, ask, reply) = harness.ask();
    assert_eq!(ask, ToolsAsk::List);
    reply.answer(Ok(json!({"tools": []})));
    let listed = harness.next();
    assert_eq!(listed["id"], "list-1");
    assert_eq!(listed["result"], json!({"tools": []}));

    harness.send(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"pane_list","arguments":{"x":1}}}"#);
    let (_, ask, reply) = harness.ask();
    assert_eq!(
        ask,
        ToolsAsk::Call {
            name: "pane_list".to_owned(),
            arguments: json!({"x": 1})
        }
    );
    reply.answer(Ok(
        json!({"content": [{"type": "text", "text": "ok"}], "isError": false}),
    ));
    let called = harness.next();
    assert_eq!(called["id"], 2);
    assert_eq!(called["result"]["content"][0]["text"], "ok");

    harness.send(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"x"}}"#);
    let (_, ask, reply) = harness.ask();
    assert_eq!(
        ask,
        ToolsAsk::Call {
            name: "x".to_owned(),
            arguments: json!({})
        },
        "no arguments is an empty object"
    );
    drop(reply);
    let dropped = harness.next();
    assert_eq!(dropped["id"], 3);
    assert_eq!(dropped["error"]["data"]["reason"], "dropped");
    assert!(harness.finish().is_empty());
}

/// **The version a client asks for is answered when this loop speaks it, and Folio's otherwise**;
/// no instructions line when there is none.
#[test]
fn the_protocol_version_is_the_clients_when_spoken_and_folios_otherwise() {
    for (asked, answered) in [
        ("2025-03-26", "2025-03-26"),
        ("2024-11-05", "2024-11-05"),
        ("2099-01-01", MCP_PROTOCOL_VERSION),
    ] {
        let mut harness = Harness::start(None);
        harness.send(&format!(
            r#"{{"jsonrpc":"2.0","id":1,"method":"initialize","params":{{"protocolVersion":"{asked}"}}}}"#
        ));
        let answer = harness.next();
        assert_eq!(
            answer["result"]["protocolVersion"], answered,
            "asked {asked}"
        );
        assert!(answer["result"].get("instructions").is_none());
        harness.finish();
    }
}

/// **An unknown method's error, a malformed line's error, and the loop alive after both**; an
/// array and a request before `initialize` refused; `ping` answered before and after.
#[test]
fn errors_are_answered_and_the_loop_goes_on() {
    let mut harness = Harness::start(None);
    harness.send(r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#);
    let early = harness.next();
    assert_eq!(early["id"], 1);
    assert_eq!(early["error"]["data"]["reason"], "not_initialized");
    harness.send(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#);
    assert_eq!(harness.next()["result"], json!({}));
    harness.initialize();

    harness.send("{this is not json");
    let malformed = harness.next();
    assert_eq!(malformed["id"], Value::Null);
    assert_eq!(malformed["error"]["code"], PARSE_ERROR);
    assert_eq!(malformed["error"]["data"]["reason"], "parse_error");

    harness.send_bytes(b"\xff\xfe\n");
    assert_eq!(harness.next()["error"]["data"]["reason"], "parse_error");

    harness.send(r#"[{"jsonrpc":"2.0","id":5,"method":"ping"}]"#);
    assert_eq!(harness.next()["error"]["data"]["reason"], "invalid_request");

    harness.send(r#"{"jsonrpc":"2.0","id":6,"method":"resources/list"}"#);
    let unknown = harness.next();
    assert_eq!(unknown["id"], 6);
    assert_eq!(unknown["error"]["code"], METHOD_NOT_FOUND);
    assert_eq!(unknown["error"]["data"]["reason"], "method_not_found");

    harness.send(r#"{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"arguments":{}}}"#);
    assert_eq!(harness.next()["error"]["data"]["reason"], "invalid_params");

    harness.send("");
    harness.send(r#"{"jsonrpc":"2.0","id":8,"method":"ping"}"#);
    let alive = harness.next();
    assert_eq!(alive["id"], 8, "the loop is alive after every refusal");
    assert!(harness.finish().is_empty());
}

/// **Ids matched under out-of-order completion**: three calls answered last first, each answer
/// under its own id, written in the order they completed.
#[test]
fn replies_completed_out_of_order_each_carry_their_own_id() {
    let mut harness = Harness::start(None);
    harness.initialize();
    harness.send(r#"{"jsonrpc":"2.0","id":"a","method":"tools/call","params":{"name":"t","arguments":{"n":1}}}"#);
    harness.send(r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"t","arguments":{"n":2}}}"#);
    harness.send(r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"t","arguments":{"n":3}}}"#);
    let mut asks: Vec<_> = (0..3).map(|_| harness.ask()).collect();
    let arguments_of = |ask: &ToolsAsk| match ask {
        ToolsAsk::Call { arguments, .. } => arguments["n"].clone(),
        ToolsAsk::List => Value::Null,
    };
    while let Some((_, ask, reply)) = asks.pop() {
        let n = arguments_of(&ask);
        reply.answer(Ok(json!({"n": n})));
    }
    for expected in [
        (json!(3), json!(3)),
        (json!(2), json!(2)),
        (json!("a"), json!(1)),
    ] {
        let answer = harness.next();
        assert_eq!(answer["id"], expected.0);
        assert_eq!(
            answer["result"]["n"], expected.1,
            "id {} answered with its own call",
            expected.0
        );
    }
    harness.finish();
}

/// **A slow call does not block the next read**: the backend holds one call's reply while two more
/// lines are read and answered.
#[test]
fn a_slow_call_does_not_block_reading_the_next_line() {
    let mut harness = Harness::start(None);
    harness.initialize();
    harness.send(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"card_ask","arguments":{}}}"#);
    let (_, _, held) = harness.ask();
    harness.send(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#);
    assert_eq!(
        harness.next()["id"],
        2,
        "ping answered while the call waits"
    );
    harness.send(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#);
    let (_, _, list) = harness.ask();
    list.answer(Ok(json!({"tools": []})));
    assert_eq!(harness.next()["id"], 3);
    held.answer(Ok(json!({"late": true})));
    let late = harness.next();
    assert_eq!(late["id"], 1);
    assert_eq!(late["result"]["late"], true);
    harness.finish();
}

/// **An id is used once per session**: reused while pending and after its answer, refused, and the
/// first request untouched; a notification is never answered.
#[test]
fn a_reused_id_is_refused_and_the_first_request_kept() {
    let mut harness = Harness::start(None);
    harness.initialize();
    harness.send(r#"{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"t"}}"#);
    let (_, _, first) = harness.ask();
    harness.send(r#"{"jsonrpc":"2.0","id":9,"method":"tools/list"}"#);
    let reused = harness.next();
    assert_eq!(reused["id"], 9);
    assert_eq!(reused["error"]["data"]["reason"], "id_reused");
    first.answer(Ok(json!({"first": true})));
    assert_eq!(
        harness.next()["result"]["first"],
        true,
        "the first is answered"
    );
    harness.send(r#"{"jsonrpc":"2.0","id":9,"method":"ping"}"#);
    assert_eq!(
        harness.next()["error"]["data"]["reason"],
        "id_reused",
        "after its answer too"
    );
    harness.send(r#"{"jsonrpc":"2.0","id":"9","method":"ping"}"#);
    assert_eq!(
        harness.next()["result"],
        json!({}),
        "the string \"9\" is another id"
    );
    harness.send(r#"{"jsonrpc":"2.0","method":"notifications/progress","params":{}}"#);
    harness.send(r#"{"jsonrpc":"2.0","id":10,"method":"ping"}"#);
    assert_eq!(harness.next()["id"], 10, "the notification got no answer");
    harness.finish();
}

/// **A cancellation reaches the backend while stdin is still read, and the cancelled request gets
/// no response**, even when the backend answers it afterwards.
#[test]
fn a_cancelled_request_is_told_to_the_backend_and_never_answered() {
    let mut harness = Harness::start(None);
    harness.initialize();
    harness
        .send(r#"{"jsonrpc":"2.0","id":"c","method":"tools/call","params":{"name":"card_ask"}}"#);
    let (key, _, reply) = harness.ask();
    harness.send(r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"c","reason":"user"}}"#);
    match harness.heard() {
        Heard::Cancel(cancelled) => assert_eq!(cancelled, key),
        _ => panic!("the backend was told of the cancellation"),
    }
    reply.answer(Ok(json!({"too": "late"})));
    harness.send(r#"{"jsonrpc":"2.0","id":"d","method":"ping"}"#);
    assert_eq!(
        harness.next()["id"],
        "d",
        "nothing was written for the cancelled call"
    );
    assert!(harness.finish().is_empty());
}

/// **The in-flight bound**: one request past [`MAX_IN_FLIGHT`] is refused at once, and room comes
/// back as answers go out.
#[test]
fn a_request_past_the_in_flight_bound_is_refused_at_once() {
    let mut harness = Harness::start(None);
    harness.initialize();
    for id in 0..MAX_IN_FLIGHT {
        harness.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"tools/call","params":{{"name":"t"}}}}"#,
            id + 100
        ));
    }
    let mut held: Vec<_> = (0..MAX_IN_FLIGHT).map(|_| harness.ask().2).collect();
    harness.send(r#"{"jsonrpc":"2.0","id":"over","method":"tools/list"}"#);
    let over = harness.next();
    assert_eq!(over["id"], "over");
    assert_eq!(over["error"]["code"], TOO_MANY_IN_FLIGHT);
    assert_eq!(over["error"]["data"]["reason"], "too_many_in_flight");
    held.pop().expect("a held call").answer(Ok(json!({})));
    let _ = harness.next();
    harness.send(r#"{"jsonrpc":"2.0","id":"room","method":"tools/list"}"#);
    let (_, ask, reply) = harness.ask();
    assert_eq!(ask, ToolsAsk::List, "room came back");
    reply.answer(Ok(json!({"tools": []})));
    assert_eq!(harness.next()["id"], "room");
    for reply in held {
        reply.answer(Ok(json!({})));
        let _ = harness.next();
    }
    harness.finish();
}

/// RED (T-05-MCP-SERVER fix round, review finding 3) — **a cancelled request keeps its room until
/// the backend lets go of its reply**: a client that sends a request and its cancellation in turn
/// meets the in-flight bound as one that only sends requests, so the backend never holds more than
/// the bound's worth of work; each held reply says it is no longer wanted, and letting one go gives
/// its room back.
///
/// MUTATION: count only the requests whose answer is wanted (give the room back at the
/// cancellation) and the request past the bound is handed to the backend instead of refused.
#[test]
fn a_cancelled_request_keeps_its_room_until_the_backend_lets_go_of_it() {
    let mut harness = Harness::start(None);
    harness.initialize();
    let mut held = Vec::new();
    for id in 100..100 + MAX_IN_FLIGHT {
        harness.send(&format!(
            r#"{{"jsonrpc":"2.0","id":{id},"method":"tools/call","params":{{"name":"t"}}}}"#
        ));
        let (key, _, reply) = harness.ask();
        assert!(reply.is_wanted(), "a request just handed over is wanted");
        harness.send(&format!(
            r#"{{"jsonrpc":"2.0","method":"notifications/cancelled","params":{{"requestId":{id}}}}}"#
        ));
        match harness.heard() {
            Heard::Cancel(cancelled) => assert_eq!(cancelled, key),
            _ => panic!("the backend was told of the cancellation"),
        }
        assert!(!reply.is_wanted(), "a cancelled request is not wanted");
        held.push(reply);
    }
    harness.send(r#"{"jsonrpc":"2.0","id":"over","method":"tools/call","params":{"name":"t"}}"#);
    harness.send(r#"{"jsonrpc":"2.0","id":"after","method":"ping"}"#);
    let over = harness.next();
    assert_eq!(
        over["id"], "over",
        "refused before the ping's answer: {over}"
    );
    assert_eq!(over["error"]["data"]["reason"], "too_many_in_flight");
    assert_eq!(harness.next()["id"], "after");
    drop(held.pop());
    harness.send(r#"{"jsonrpc":"2.0","id":"room","method":"tools/list"}"#);
    let (_, ask, reply) = harness.ask();
    assert_eq!(ask, ToolsAsk::List, "a reply let go of gave its room back");
    reply.answer(Ok(json!({"tools": []})));
    assert_eq!(harness.next()["id"], "room");
    drop(held);
    assert!(
        harness.finish().is_empty(),
        "nothing was written for a cancelled request"
    );
}

/// **A line past [`MAX_LINE_BYTES`] is thrown away to its break and refused**; the next line is read.
#[test]
fn an_oversized_line_is_refused_and_the_next_one_read() {
    let mut harness = Harness::start(None);
    harness.initialize();
    let writer = std::thread::spawn({
        let mut input = harness.input.take().expect("standard input is open");
        move || {
            let chunk = vec![b'x'; 64 * 1024];
            let mut sent = 0;
            while sent <= MAX_LINE_BYTES {
                input.write_all(&chunk).expect("a chunk is written");
                sent += chunk.len();
            }
            input
                .write_all(b"\n{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n")
                .expect("the break and a ping are written");
            input
        }
    });
    let refused = harness.next();
    assert_eq!(refused["id"], Value::Null);
    assert_eq!(refused["error"]["data"]["reason"], "line_too_long");
    assert_eq!(harness.next()["id"], 1, "the line after it is served");
    harness.input = Some(writer.join().expect("the writer returns"));
    harness.finish();
}

/// **The end of standard input ends the session**: the backend hears it, a waiting call's late
/// answer goes nowhere, and standard output closes after the lines already said.
#[test]
fn the_end_of_input_ends_the_session_and_the_backend_hears_it() {
    let mut harness = Harness::start(None);
    harness.initialize();
    harness.send(r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"t"}}"#);
    let (_, _, waiting) = harness.ask();
    drop(harness.input.take());
    assert!(matches!(harness.heard(), Heard::Ended));
    waiting.answer(Ok(json!({"late": true})));
    assert!(
        harness.finish().is_empty(),
        "standard output carried nothing more"
    );
}

/// **`notifications/tools/list_changed` reaches the client once it is listening**, as one whole
/// message.
#[test]
fn a_changed_list_is_told_to_a_listening_client() {
    let mut harness = Harness::start(None);
    harness.send(r#"{"jsonrpc":"2.0","id":0,"method":"initialize","params":{}}"#);
    let _ = harness.next();
    harness.send(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    let Heard::Attached(notifier) = harness.heard() else {
        panic!("the backend is attached");
    };
    notifier.tools_list_changed();
    let told = harness.next();
    assert_eq!(told["method"], "notifications/tools/list_changed");
    assert!(told.get("id").is_none(), "a notification has no id");
    harness.finish();
}
