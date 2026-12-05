//! **The server loop** (MCN §2, "`folio mcp`'s own loop"; C6 finding 9): reading standard input
//! never waits on an answer; one writer owns standard output.
//!
//! [`serve_mcp`] runs on the caller's thread and is the only reader. It answers `initialize` and
//! `ping` itself, refuses what is not a message, and hands `tools/list` and `tools/call` to the
//! [`McpBackend`] with a one-shot [`McpReply`] the backend completes from any thread, whenever its
//! answer is ready. The reader goes straight on to the next line: a call waiting on a person and
//! the request behind it run side by side. Replies are written by one writer thread, each a whole
//! line, in the order they complete, each under its own request's id.
//!
//! **Ids** (MCN §2): an id is used once per session — a second request with an id already used,
//! answered or not, is refused and the first is left as it is. A notification is never answered.
//! A request cancelled by `notifications/cancelled` gets no response (MCP 2025-06-18's
//! cancellation page); the backend is told, and an answer it gives later is dropped.
//!
//! **Bounds**: [`MAX_IN_FLIGHT`] requests the backend holds at once, and [`MAX_LINE_BYTES`] per
//! line. Past either the request is answered at once with a structured error and the loop goes on.
//! A request is held from its dispatch until the backend answers or lets go of its [`McpReply`] —
//! **a cancellation does not give its room back**: it only stops the answer from being written, so
//! a client that sends request and cancellation in turn meets the bound as one that only sends
//! requests, and the backend never holds more than the bound's worth of queued work. The backend
//! asks [`McpReply::is_wanted`] before it starts a request's work, and lets go of a cancelled one
//! unstarted.

use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use bt_effects::admission::WorkerCtx;
use serde_json::{Map, Value};

use crate::message::{
    INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND, McpError, McpId,
    McpIncoming, McpLineFault, PARSE_ERROR, mcp_error_line, mcp_notification_line, mcp_result_line,
    parse_mcp_line,
};

/// **The protocol revision Folio speaks**, answered to a client that asks for one it does not.
pub const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

/// **The revisions whose methods this loop answers alike** — `initialize`, `ping`, `tools/list`,
/// `tools/call`, the two notifications — so a client asking for one of them is answered with its
/// own (the specification's version negotiation).
pub const MCP_SPOKEN_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// **The most requests the backend holds at once**, per session — answered or cancelled ones are
/// counted until the backend lets go of their reply: a `card_ask` waiting on a person and a few
/// calls beside it are far below it, and a client looping on calls, or on calls and their
/// cancellations, meets a refusal instead of an unbounded queue.
pub const MAX_IN_FLIGHT: usize = 32;

/// **The longest line read**, in bytes: four mebibytes is many times any argument object an agent
/// sends a tool, and a line past it is discarded to its line break and refused, never held whole.
pub const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// The JSON-RPC server-range code for "too many requests in flight".
pub const TOO_MANY_IN_FLIGHT: i64 = -32_000;

/// **Why the loop refused a line itself** — the closed list of `data.reason` words it writes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoopFault {
    ParseError,
    InvalidRequest,
    MethodNotFound,
    InvalidParams,
    NotInitialized,
    IdReused,
    LineTooLong,
    TooManyInFlight,
    Dropped,
}

impl LoopFault {
    /// The word under `data.reason`.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::ParseError => "parse_error",
            Self::InvalidRequest => "invalid_request",
            Self::MethodNotFound => "method_not_found",
            Self::InvalidParams => "invalid_params",
            Self::NotInitialized => "not_initialized",
            Self::IdReused => "id_reused",
            Self::LineTooLong => "line_too_long",
            Self::TooManyInFlight => "too_many_in_flight",
            Self::Dropped => "dropped",
        }
    }

    /// The error object: its code, its sentence and its word.
    #[must_use]
    pub fn error(self) -> McpError {
        let (code, message) = match self {
            Self::ParseError => (PARSE_ERROR, "The line is not JSON."),
            Self::InvalidRequest => (INVALID_REQUEST, "The line is not a JSON-RPC 2.0 request."),
            Self::MethodNotFound => (METHOD_NOT_FOUND, "No such method."),
            Self::InvalidParams => (INVALID_PARAMS, "The method's parameters are not its shape."),
            Self::NotInitialized => (INVALID_REQUEST, "The session is not initialized."),
            Self::IdReused => (INVALID_REQUEST, "The request id was already used."),
            Self::LineTooLong => (INVALID_REQUEST, "The line is longer than the server reads."),
            Self::TooManyInFlight => (TOO_MANY_IN_FLIGHT, "Too many requests are in flight."),
            Self::Dropped => (INTERNAL_ERROR, "The request was dropped unanswered."),
        };
        McpError::new(code, message, self.word())
    }
}

/// **What the server says about itself in `initialize`**: its name and version, and the one line
/// of `instructions` it gives, if any.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpServerInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub instructions: Option<String>,
}

/// **A request the backend answers.**
#[derive(Clone, Debug, PartialEq)]
pub enum ToolsAsk {
    /// `tools/list`.
    List,
    /// `tools/call`: the tool's name and its arguments object (empty when the client sent none).
    Call { name: String, arguments: Value },
}

/// **One request handed to the backend**, the key the loop knows it by — apart from the client's
/// id, which never leaves the loop.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct McpCallKey(u64);

impl McpCallKey {
    /// The number, for a test or a trace.
    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// **What answers the tools**: `folio mcp`'s link to the running Folio in the product, a fake in a
/// test. Every method is called on the reader's thread and **must not wait** for an answer: an
/// answer goes back through the [`McpReply`], from any thread.
pub trait McpBackend {
    /// The client said `notifications/initialized`; from now on `notifier` may tell it the list
    /// changed.
    fn attach(&self, notifier: McpNotifier);

    /// Answer `ask` through `reply`, now or later.
    fn ask(&self, key: McpCallKey, ask: ToolsAsk, reply: McpReply);

    /// The client cancelled `key`: whatever it started may already have had its effect.
    fn cancel(&self, key: McpCallKey);

    /// Standard input ended: the session is over.
    fn ended(&self);
}

/// **How the loop starts its writer thread** — the caller's door, so this crate starts no thread
/// of its own.
pub trait McpSpawn {
    /// Run `body` on a new thread called `name`.
    ///
    /// # Errors
    ///
    /// When no thread could be started; `body` has not run.
    fn spawn(&self, name: &'static str, body: Box<dyn FnOnce() + Send>) -> io::Result<()>;
}

/// The state the reader, the writer's feed and every reply share.
struct Wire {
    /// The writer's feed; `None` once the session has ended.
    lines: Mutex<Option<mpsc::Sender<String>>>,
    /// The requests whose answer the client still waits for, by key, with the id each is
    /// answered under.
    pending: Mutex<HashMap<McpCallKey, McpId>>,
    /// The replies the backend holds — pending or cancelled, not yet answered or let go of: the
    /// count [`MAX_IN_FLIGHT`] bounds.
    held: AtomicUsize,
    /// Whether the client said `notifications/initialized`.
    listening: AtomicBool,
}

impl Wire {
    fn say(&self, line: String) {
        if let Some(lines) = self
            .lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .as_ref()
        {
            let _ = lines.send(line);
        }
    }

    fn pending(&self) -> std::sync::MutexGuard<'_, HashMap<McpCallKey, McpId>> {
        self.pending.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// **One request's answer, owed once.** Completed by [`McpReply::answer`] from any thread; one
/// dropped unanswered answers [`LoopFault::Dropped`], so a client never waits on a reply nobody
/// will give. An answer to a request cancelled or outlived by its session is dropped.
#[must_use = "a reply is answered"]
pub struct McpReply {
    key: McpCallKey,
    wire: Arc<Wire>,
    spent: bool,
}

impl McpReply {
    /// The request's key.
    #[must_use]
    pub const fn key(&self) -> McpCallKey {
        self.key
    }

    /// **Whether the client still waits for this answer**: false once it cancelled the request or
    /// the session ended. A backend asks before it starts the request's work, and lets go of the
    /// reply unstarted when the answer is not wanted — which also gives its room back.
    #[must_use]
    pub fn is_wanted(&self) -> bool {
        self.wire.pending().contains_key(&self.key)
    }

    /// **Answer the request**: its result, or an error.
    pub fn answer(mut self, outcome: Result<Value, McpError>) {
        self.settle(outcome);
    }

    fn settle(&mut self, outcome: Result<Value, McpError>) {
        self.spent = true;
        self.wire.held.fetch_sub(1, Ordering::AcqRel);
        let Some(id) = self.wire.pending().remove(&self.key) else {
            return;
        };
        self.wire.say(match outcome {
            Ok(result) => mcp_result_line(&id, result),
            Err(error) => mcp_error_line(Some(&id), &error),
        });
    }
}

impl Drop for McpReply {
    fn drop(&mut self) {
        if !self.spent {
            self.settle(Err(LoopFault::Dropped.error()));
        }
    }
}

impl std::fmt::Debug for McpReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpReply").field("key", &self.key).finish()
    }
}

/// **The backend's way to say the tool list changed** — `notifications/tools/list_changed`, sent
/// only once the client is listening.
#[derive(Clone)]
pub struct McpNotifier {
    wire: Arc<Wire>,
}

impl McpNotifier {
    /// Tell the client the tools changed.
    pub fn tools_list_changed(&self) {
        if self.wire.listening.load(Ordering::Acquire) {
            self.wire.say(mcp_notification_line(
                "notifications/tools/list_changed",
                None,
            ));
        }
    }
}

impl std::fmt::Debug for McpNotifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("McpNotifier")
    }
}

/// One line off the input.
enum LineRead {
    Line(Vec<u8>),
    TooLong,
    End,
}

/// **Read one line, never holding more than `bound` bytes of it**: a longer line is read to its
/// line break and thrown away, and said to be too long.
fn read_mcp_line(input: &mut impl BufRead, bound: usize) -> io::Result<LineRead> {
    let mut line = Vec::new();
    let mut over = false;
    loop {
        let available = match input.fill_buf() {
            Ok(available) => available,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if available.is_empty() {
            return Ok(if over {
                LineRead::TooLong
            } else if line.is_empty() {
                LineRead::End
            } else {
                LineRead::Line(line)
            });
        }
        let (take, used, ended) = match available.iter().position(|byte| *byte == b'\n') {
            Some(at) => (at, at + 1, true),
            None => (available.len(), available.len(), false),
        };
        if !over {
            if line.len() + take > bound {
                over = true;
                line = Vec::new();
            } else {
                line.extend_from_slice(&available[..take]);
            }
        }
        input.consume(used);
        if ended {
            return Ok(if over {
                LineRead::TooLong
            } else {
                LineRead::Line(line)
            });
        }
    }
}

/// The reader's own state across lines.
struct Session<'a, B: McpBackend> {
    wire: Arc<Wire>,
    backend: &'a B,
    info: McpServerInfo,
    used: HashSet<String>,
    initialized: bool,
    attached: bool,
    next_key: u64,
}

impl<B: McpBackend> Session<'_, B> {
    fn refuse(&self, id: Option<&McpId>, fault: LoopFault) {
        self.wire.say(mcp_error_line(id, &fault.error()));
    }

    fn line(&mut self, bytes: &[u8]) {
        let Ok(text) = std::str::from_utf8(bytes) else {
            self.refuse(None, LoopFault::ParseError);
            return;
        };
        let text = text.strip_suffix('\r').unwrap_or(text);
        if text.trim().is_empty() {
            return;
        }
        match parse_mcp_line(text) {
            Ok(McpIncoming::Request { id, method, params }) => self.request(&id, &method, params),
            Ok(McpIncoming::Notification { method, params }) => {
                self.notification(&method, params.as_ref());
            }
            // Folio asks the client nothing, so a response answers nothing here.
            Ok(McpIncoming::Response { .. }) => {}
            Err(McpLineFault::Parse) => self.refuse(None, LoopFault::ParseError),
            Err(McpLineFault::Invalid { id }) => {
                self.refuse(id.as_ref(), LoopFault::InvalidRequest);
            }
        }
    }

    fn request(&mut self, id: &McpId, method: &str, params: Option<Value>) {
        if !self.used.insert(id.key()) {
            self.refuse(Some(id), LoopFault::IdReused);
            return;
        }
        match method {
            "initialize" if self.initialized => self.refuse(Some(id), LoopFault::InvalidRequest),
            "initialize" => {
                self.initialized = true;
                let asked = params
                    .as_ref()
                    .and_then(|params| params.get("protocolVersion"))
                    .and_then(Value::as_str);
                self.wire
                    .say(mcp_result_line(id, initialize_result(&self.info, asked)));
            }
            "ping" => self
                .wire
                .say(mcp_result_line(id, Value::Object(Map::new()))),
            _ if !self.initialized => self.refuse(Some(id), LoopFault::NotInitialized),
            "tools/list" => self.dispatch(id, ToolsAsk::List),
            "tools/call" => match call_of(params.as_ref()) {
                Some(ask) => self.dispatch(id, ask),
                None => self.refuse(Some(id), LoopFault::InvalidParams),
            },
            _ => self.refuse(Some(id), LoopFault::MethodNotFound),
        }
    }

    fn dispatch(&mut self, id: &McpId, ask: ToolsAsk) {
        // Only this thread adds to the count; a reply let go of on another only lowers it.
        if self.wire.held.load(Ordering::Acquire) >= MAX_IN_FLIGHT {
            self.refuse(Some(id), LoopFault::TooManyInFlight);
            return;
        }
        self.wire.held.fetch_add(1, Ordering::AcqRel);
        self.next_key += 1;
        let key = McpCallKey(self.next_key);
        self.wire.pending().insert(key, id.clone());
        let reply = McpReply {
            key,
            wire: Arc::clone(&self.wire),
            spent: false,
        };
        self.backend.ask(key, ask, reply);
    }

    fn notification(&mut self, method: &str, params: Option<&Value>) {
        match method {
            "notifications/initialized" if self.initialized && !self.attached => {
                self.attached = true;
                self.wire.listening.store(true, Ordering::Release);
                self.backend.attach(McpNotifier {
                    wire: Arc::clone(&self.wire),
                });
            }
            "notifications/cancelled" => {
                let Some(id) = params
                    .and_then(|params| params.get("requestId"))
                    .and_then(McpId::from_value)
                else {
                    return;
                };
                let key = {
                    let mut pending = self.wire.pending();
                    let key = pending
                        .iter()
                        .find(|(_, waiting)| **waiting == id)
                        .map(|(key, _)| *key);
                    if let Some(key) = key {
                        pending.remove(&key);
                    }
                    key
                };
                if let Some(key) = key {
                    self.backend.cancel(key);
                }
            }
            _ => {}
        }
    }
}

/// `tools/call`'s parameters: a name, and an arguments object or none.
fn call_of(params: Option<&Value>) -> Option<ToolsAsk> {
    let params = params?.as_object()?;
    let name = params.get("name")?.as_str()?.to_owned();
    let arguments = match params.get("arguments") {
        None | Some(Value::Null) => Value::Object(Map::new()),
        Some(arguments @ Value::Object(_)) => arguments.clone(),
        Some(_) => return None,
    };
    Some(ToolsAsk::Call { name, arguments })
}

/// **`initialize`'s result**: the revision (the client's when this loop speaks it, otherwise
/// Folio's), the tools capability with `listChanged`, the server's name and version, and its one
/// line of instructions.
fn initialize_result(info: &McpServerInfo, asked: Option<&str>) -> Value {
    let version = asked
        .filter(|asked| MCP_SPOKEN_VERSIONS.contains(asked))
        .unwrap_or(MCP_PROTOCOL_VERSION);
    let mut tools = Map::new();
    tools.insert("listChanged".to_owned(), Value::Bool(true));
    let mut capabilities = Map::new();
    capabilities.insert("tools".to_owned(), Value::Object(tools));
    let mut server = Map::new();
    server.insert("name".to_owned(), Value::String(info.name.to_owned()));
    server.insert("version".to_owned(), Value::String(info.version.to_owned()));
    let mut result = Map::new();
    result.insert(
        "protocolVersion".to_owned(),
        Value::String(version.to_owned()),
    );
    result.insert("capabilities".to_owned(), Value::Object(capabilities));
    result.insert("serverInfo".to_owned(), Value::Object(server));
    if let Some(instructions) = &info.instructions {
        result.insert(
            "instructions".to_owned(),
            Value::String(instructions.clone()),
        );
    }
    Value::Object(result)
}

/// **Serve one MCP session over `input` and `output`** until `input` ends.
///
/// The calling thread reads — a worker, whose context `worker` is: at the end it waits for the
/// writer to finish — and a thread `spawn` starts writes. When `input` ends the backend is told
/// ([`McpBackend::ended`]), the requests still waiting are forgotten (their answers go nowhere), the
/// lines already written are flushed, and this returns.
///
/// # Errors
///
/// When the writer's thread cannot be started. A read error on `input` ends the session as its end
/// does; a write error on `output` ends the writing, and the reader goes on to its end.
pub fn serve_mcp<B: McpBackend>(
    _worker: &WorkerCtx,
    mut input: impl BufRead,
    mut output: impl Write + Send + 'static,
    info: McpServerInfo,
    backend: &B,
    spawn: &impl McpSpawn,
) -> io::Result<()> {
    let (lines, feed) = mpsc::channel::<String>();
    let (wrote_all, written) = mpsc::channel::<()>();
    spawn.spawn(
        "folio-mcp-writer",
        Box::new(move || {
            let _done = wrote_all;
            for line in feed {
                let whole = output
                    .write_all(line.as_bytes())
                    .and_then(|()| output.write_all(b"\n"))
                    .and_then(|()| output.flush());
                if whole.is_err() {
                    break;
                }
            }
        }),
    )?;
    let wire = Arc::new(Wire {
        lines: Mutex::new(Some(lines)),
        pending: Mutex::new(HashMap::new()),
        held: AtomicUsize::new(0),
        listening: AtomicBool::new(false),
    });
    let mut session = Session {
        wire: Arc::clone(&wire),
        backend,
        info,
        used: HashSet::new(),
        initialized: false,
        attached: false,
        next_key: 0,
    };
    loop {
        match read_mcp_line(&mut input, MAX_LINE_BYTES) {
            Ok(LineRead::Line(bytes)) => session.line(&bytes),
            Ok(LineRead::TooLong) => session.refuse(None, LoopFault::LineTooLong),
            Ok(LineRead::End) | Err(_) => break,
        }
    }
    backend.ended();
    wire.pending().clear();
    drop(
        wire.lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(),
    );
    // The writer ends once every line already said is written: its feed has no sender left.
    let _ = written.recv();
    Ok(())
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
