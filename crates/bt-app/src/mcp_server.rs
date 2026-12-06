//! **`folio mcp`: Folio's MCP server over stdio** — the one server every agent's entry starts
//! (MC1; 0.5.0 T-05-MCP-SERVER; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §2,
//! §11 "the wire" and "the environment").
//!
//! An agent starts `folio mcp` from Folio's entry in its MCP configuration and speaks MCP on its
//! standard input and output ([`bt_mcp::serve_mcp`]: newline-delimited JSON-RPC, nothing but
//! messages on standard output). This process answers `initialize` and `ping` itself, and carries
//! `tools/list` and `tools/call` to the running Folio over the pane's tool endpoint
//! ([`bt_platform::tool_pipe`]), whose name and credential it finds in its own environment.
//!
//! **What it never does**: open a listening socket (stdio only), start Folio, take the instance
//! claim, open a window, or write the credential or the endpoint's name anywhere — no line on
//! standard output or standard error, no file. It is recognised before the flag grammar
//! (`crate::cli::mcp`), as `folio attention` is.
//!
//! **The three environments** (MCN §2, "outside a Folio pane"):
//!
//! - **Outside a pane** — neither `FOLIO_TOOL_CAP` nor `FOLIO_TOOL_PIPE`: `initialize` succeeds
//!   with one line of instructions saying so, `tools/list` is empty, and a call is refused with
//!   that line.
//! - **One of the two missing** — Codex forwards only what its entry's `env_vars` lists, and a
//!   person may have edited that list: the instructions line names the missing variable and the
//!   entry that must pass it; the list is empty; a call is refused with that line. **Never a guess
//!   at the endpoint.**
//! - **Both present**: the link to Folio is made at the first `tools/list` or `tools/call`, and
//!   again at the next one whenever none stands. When Folio is not running each request that needs
//!   it — `tools/list` as well as `tools/call` — fails with the structured `folio_not_running`
//!   error, never an empty list (which would say there are no tools, not that Folio is not
//!   running), and the loop goes on; the process ends only when standard input does.
//!
//! **The wire to Folio** ([`bt_platform::tool_frame`]): one connection for the session. The client
//! asks who answered before it writes its hello — the only frame that carries the credential — and
//! then each request goes as a frame with a request id this process mints, unique on the
//! connection; Folio's answers come back by that id, in whatever order they complete. The bodies
//! are JSON:
//!
//! | frame | body |
//! |---|---|
//! | `hello` | `{"wire":1,"credential":"<FOLIO_TOOL_CAP>"}` |
//! | `welcome` / `refused` | empty / the refusal's word |
//! | `list` | `{}` |
//! | `call` | `{"name":<tool>,"arguments":<object>}` |
//! | `cancel` | empty |
//! | `listed` / `answered` | `{"result":<the MCP result>}` or `{"error":<a JSON-RPC error object>}` |
//! | `changed` | empty: `notifications/tools/list_changed` |
//!
//! The MCP id never crosses the pipe, and Folio mints its own operation id (MCN §2: three ids).
//! Folio's side of this wire — opening the endpoint, the action log's line, the tool face — is
//! ticket 24's.

use std::collections::HashMap;
use std::ffi::OsString;
use std::io;
use std::sync::{Arc, Mutex, PoisonError, mpsc};

use bt_mcp::{
    INVALID_REQUEST, McpBackend, McpCallKey, McpError, McpNotifier, McpReply, McpServerInfo,
    McpSpawn, ToolsAsk,
};
use bt_platform::admission::WorkerCtx;
use bt_platform::tool_frame::{ToolFrame, ToolFrameKind, ToolHeard, ToolLinkFault, ToolSendFault};
use bt_platform::tool_pipe::ToolLink;
use serde_json::{Map, Value};

use crate::tool_credential::{TOOL_CAP_VARIABLE, TOOL_PIPE_VARIABLE};

/// The wire's version, said in the hello.
const TOOL_WIRE_VERSION: u64 = 1;

/// **The words Folio's tool face refuses a hello with** (`bt_workbench::tool_face::CallRefusal`'s
/// three for `initialize`); any other word is said as `refused`.
const HELLO_REFUSALS: [&str; 3] = ["unknown_credential", "starting", "child_gone"];

/// **Why `folio mcp` answers a request with an error of its own** — the closed list of the words it
/// writes under `data.reason`, each with its code and its sentence (EN only; each states a fact and
/// claims no safety).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ToolsFault {
    /// Neither variable: this agent was not started in a Folio pane.
    OutsidePane,
    /// One variable did not reach this process; the other did.
    VariableMissing(&'static str),
    /// Nothing listens at the endpoint.
    FolioNotRunning,
    /// What answered at the endpoint is not Folio, or the name is no endpoint's.
    EndpointNotFolio,
    /// Folio refused the credential, with the face's word.
    CredentialRefused(String),
    /// Folio did not answer the hello.
    NoAnswer,
    /// The link ended while the request waited: its outcome is unknown.
    FolioGone,
    /// The request, or its answer, is longer than the endpoint carries.
    FrameTooLong,
    /// Folio's answer was not one this process can read.
    UnreadableAnswer,
}

impl ToolsFault {
    /// The word under `data.reason`.
    pub(crate) const fn word(&self) -> &'static str {
        match self {
            Self::OutsidePane => "outside_pane",
            Self::VariableMissing(_) => "variable_missing",
            Self::FolioNotRunning => "folio_not_running",
            Self::EndpointNotFolio => "endpoint_not_folio",
            Self::CredentialRefused(_) => "credential_refused",
            Self::NoAnswer => "no_answer",
            Self::FolioGone => "folio_gone",
            Self::FrameTooLong => "frame_too_long",
            Self::UnreadableAnswer => "unreadable_answer",
        }
    }

    /// The JSON-RPC code: the server range, one per fault; a request too long is an invalid one.
    pub(crate) const fn code(&self) -> i64 {
        match self {
            Self::OutsidePane => -32_001,
            Self::VariableMissing(_) => -32_002,
            Self::FolioNotRunning => -32_003,
            Self::EndpointNotFolio => -32_004,
            Self::CredentialRefused(_) => -32_005,
            Self::FolioGone => -32_006,
            Self::NoAnswer => -32_007,
            Self::UnreadableAnswer => -32_008,
            Self::FrameTooLong => INVALID_REQUEST,
        }
    }

    /// The sentence. Never the credential, never the endpoint's name or path.
    pub(crate) fn sentence(&self) -> String {
        match self {
            Self::OutsidePane => {
                "Folio's tools are not available here: this agent was not started in a Folio pane."
                    .to_owned()
            }
            Self::VariableMissing(variable) => format!(
                "Folio's tools are off: {variable} did not reach this server. The folio entry in \
                 the agent's MCP configuration must pass it; for Codex, list it in env_vars of \
                 [mcp_servers.folio]."
            ),
            Self::FolioNotRunning => "Folio is not running.".to_owned(),
            Self::EndpointNotFolio => "The endpoint in FOLIO_TOOL_PIPE is not Folio's.".to_owned(),
            Self::CredentialRefused(word) => {
                format!("This pane's tool credential is no longer valid ({word}).")
            }
            Self::NoAnswer => "Folio did not answer.".to_owned(),
            Self::FolioGone => {
                "Folio stopped before answering; the call's outcome is unknown.".to_owned()
            }
            Self::FrameTooLong => {
                "The call or its answer is longer than Folio's endpoint carries.".to_owned()
            }
            Self::UnreadableAnswer => "Folio's answer could not be read.".to_owned(),
        }
    }

    /// The error object.
    pub(crate) fn error(&self) -> McpError {
        McpError::new(self.code(), &self.sentence(), self.word())
    }

    /// What a failed connection means to the agent.
    pub(crate) fn of_link(fault: ToolLinkFault) -> Self {
        match fault {
            ToolLinkFault::NotAnEndpoint | ToolLinkFault::NotFolio => Self::EndpointNotFolio,
            ToolLinkFault::Absent | ToolLinkFault::Failed(_) => Self::FolioNotRunning,
            ToolLinkFault::Refused(word) => Self::CredentialRefused(
                HELLO_REFUSALS
                    .into_iter()
                    .find(|known| *known == word)
                    .unwrap_or("refused")
                    .to_owned(),
            ),
            ToolLinkFault::NoAnswer => Self::NoAnswer,
        }
    }

    /// What a link that broke under a write means to every request waiting on it: a peer that did
    /// not take the frame in time did not answer; any other failure is the link's end, and each
    /// request's outcome is unknown.
    pub(crate) fn of_broken_send(error: &io::Error) -> Self {
        if matches!(
            error.kind(),
            io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
        ) {
            Self::NoAnswer
        } else {
            Self::FolioGone
        }
    }
}

/// **The tool credential, held**: its `Debug` says nothing of it, so no trace can carry it.
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct HeldCredential(String);

impl std::fmt::Debug for HeldCredential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("HeldCredential(..)")
    }
}

/// **What this process found in its environment.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ToolsEnvironment {
    /// Neither variable.
    Outside,
    /// One variable, and this one missing.
    Missing(&'static str),
    /// Both.
    Present {
        credential: HeldCredential,
        endpoint: String,
    },
}

/// **The environment, read from the two values `FOLIO_TOOL_CAP` and `FOLIO_TOOL_PIPE` had** — an
/// empty value is a missing one. Nothing else is consulted: a missing endpoint is never guessed.
pub(crate) fn environment_of(cap: Option<OsString>, pipe: Option<OsString>) -> ToolsEnvironment {
    let given = |value: Option<OsString>| {
        value
            .filter(|value| !value.is_empty())
            .map(|value| value.to_string_lossy().into_owned())
    };
    match (given(cap), given(pipe)) {
        (None, None) => ToolsEnvironment::Outside,
        (Some(_), None) => ToolsEnvironment::Missing(TOOL_PIPE_VARIABLE),
        (None, Some(_)) => ToolsEnvironment::Missing(TOOL_CAP_VARIABLE),
        (Some(credential), Some(endpoint)) => ToolsEnvironment::Present {
            credential: HeldCredential(credential),
            endpoint,
        },
    }
}

/// **The one effect `folio mcp` has on the machine beyond its own streams and threads**:
/// connecting to the endpoint. Nothing starts a process; nothing listens. Its threads come from the
/// thread door, each started where it is named.
pub(crate) trait ToolsWorld: Send + Sync + 'static {
    /// Connect to `endpoint` and say `hello` ([`ToolLink::connect`] in the product), on the link's
    /// worker.
    fn connect(
        &self,
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
    ) -> Result<ToolLink, ToolLinkFault>;
}

/// The product's world.
pub(crate) struct Machine;

impl ToolsWorld for Machine {
    fn connect(
        &self,
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
    ) -> Result<ToolLink, ToolLinkFault> {
        ToolLink::connect(worker, endpoint, hello)
    }
}

/// The loop's writer, started by the thread door.
struct Spawner;

impl McpSpawn for Spawner {
    fn spawn(&self, name: &'static str, body: Box<dyn FnOnce() + Send>) -> io::Result<()> {
        bt_platform::spawn_at_priority(name, bt_platform::ThreadPriority::Normal, move |_worker| {
            body();
        })
        .map(drop)
    }
}

/// **The tools when there are none to reach**: outside a pane, or a variable missing. The list is
/// empty and every call is refused with the reason.
struct NoTools(ToolsFault);

impl McpBackend for NoTools {
    fn attach(&self, _notifier: McpNotifier) {}

    fn ask(&self, _key: McpCallKey, ask: ToolsAsk, reply: McpReply) {
        reply.answer(match ask {
            ToolsAsk::List => Ok(listing_of_nothing()),
            ToolsAsk::Call { .. } => Err(self.0.error()),
        });
    }

    fn cancel(&self, _key: McpCallKey) {}

    fn ended(&self) {}
}

/// `tools/list`'s result with no tools in it.
fn listing_of_nothing() -> Value {
    let mut result = Map::new();
    result.insert("tools".to_owned(), Value::Array(Vec::new()));
    Value::Object(result)
}

/// What the reader thread hands the link's worker.
enum Order {
    Attach(McpNotifier),
    Ask(McpCallKey, ToolsAsk, McpReply),
    Cancel(McpCallKey),
    End,
}

/// **The requests waiting on Folio**, by the pipe's request id, and each MCP key's request id —
/// and whether the link they wait on has ended, under the same lock: a request is registered only
/// while it has not ([`Self::register_unless_ended`]), and the end takes every request registered
/// before it ([`Self::close_off`]), so none is registered once nothing is left to answer it.
#[derive(Default)]
struct Waiting {
    by_request: HashMap<u64, McpReply>,
    request_of: HashMap<McpCallKey, u64>,
    closed: bool,
}

impl Waiting {
    fn take(&mut self, request: u64) -> Option<McpReply> {
        let reply = self.by_request.remove(&request)?;
        self.request_of.remove(&reply.key());
        Some(reply)
    }

    /// **Register `reply` under `request`** while the link stands; a link that has ended gives it
    /// back.
    fn register_unless_ended(
        &mut self,
        key: McpCallKey,
        request: u64,
        reply: McpReply,
    ) -> Result<(), McpReply> {
        if self.closed {
            return Err(reply);
        }
        self.request_of.insert(key, request);
        self.by_request.insert(request, reply);
        Ok(())
    }

    /// **The link's end**: nothing more is registered, and every request waiting is handed over to
    /// be answered.
    fn close_off(&mut self) -> Vec<McpReply> {
        self.closed = true;
        self.request_of.clear();
        self.by_request.drain().map(|(_, reply)| reply).collect()
    }
}

/// **One standing link to Folio**: the connection and the requests waiting on it.
struct Live {
    link: Arc<ToolLink>,
    waiting: Arc<Mutex<Waiting>>,
}

impl Live {
    fn held_requests(&self) -> std::sync::MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// **The tools behind the link**: every request goes to one worker thread, so the reader never
/// waits on a connect or a write.
struct LinkedTools {
    orders: Mutex<mpsc::Sender<Order>>,
}

impl LinkedTools {
    fn order(&self, order: Order) {
        let sent = self
            .orders
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(order);
        // A worker that is gone answers nothing: its order's reply, dropped with it, answers
        // `dropped` through the loop.
        drop(sent);
    }
}

impl McpBackend for LinkedTools {
    fn attach(&self, notifier: McpNotifier) {
        self.order(Order::Attach(notifier));
    }

    fn ask(&self, key: McpCallKey, ask: ToolsAsk, reply: McpReply) {
        self.order(Order::Ask(key, ask, reply));
    }

    fn cancel(&self, key: McpCallKey) {
        self.order(Order::Cancel(key));
    }

    fn ended(&self) {
        self.order(Order::End);
    }
}

/// The hello's body: the wire's version and the credential, once.
pub(crate) fn hello_of(credential: &HeldCredential) -> Vec<u8> {
    let mut hello = Map::new();
    hello.insert("wire".to_owned(), Value::from(TOOL_WIRE_VERSION));
    hello.insert("credential".to_owned(), Value::String(credential.0.clone()));
    Value::Object(hello).to_string().into_bytes()
}

/// A request's frame kind and body.
pub(crate) fn frame_of(ask: ToolsAsk) -> (ToolFrameKind, Vec<u8>) {
    match ask {
        ToolsAsk::List => (ToolFrameKind::List, b"{}".to_vec()),
        ToolsAsk::Call { name, arguments } => {
            let mut call = Map::new();
            call.insert("name".to_owned(), Value::String(name));
            call.insert("arguments".to_owned(), arguments);
            (
                ToolFrameKind::Call,
                Value::Object(call).to_string().into_bytes(),
            )
        }
    }
}

/// **Folio's answer, as the agent is told it**: its result, or its error object, relayed.
pub(crate) fn answer_of(body: &[u8]) -> Result<Value, McpError> {
    let Ok(Value::Object(mut answer)) = serde_json::from_slice::<Value>(body) else {
        return Err(ToolsFault::UnreadableAnswer.error());
    };
    if let Some(result) = answer.remove("result") {
        return Ok(result);
    }
    answer
        .get("error")
        .and_then(McpError::from_value)
        .map_or_else(|| Err(ToolsFault::UnreadableAnswer.error()), Err)
}

/// **The link's reader**: each answer to the request it names, each change told, and — when the
/// link ends — the link closed, so nothing more is written on a connection whose peer has stopped
/// talking (a Unix peer can shut its writing half and still read), and every request still waiting
/// answered that Folio is gone. The waiting requests are closed off before the link is: a request
/// the worker registers after that is refused ([`Waiting::register_unless_ended`]) and goes on a
/// new connection.
fn read_link(
    worker: &WorkerCtx,
    link: &ToolLink,
    waiting: &Mutex<Waiting>,
    notifier: &Mutex<Option<McpNotifier>>,
) {
    let lock = || waiting.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        match link.receive(worker) {
            Ok(ToolHeard::Frame(frame)) => match frame.kind {
                ToolFrameKind::Listed | ToolFrameKind::Answered => {
                    let reply = lock().take(frame.request);
                    if let Some(reply) = reply {
                        reply.answer(answer_of(&frame.body));
                    }
                }
                ToolFrameKind::Changed => {
                    if let Some(notifier) = notifier
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .as_ref()
                    {
                        notifier.tools_list_changed();
                    }
                }
                _ => {}
            },
            Ok(ToolHeard::TooLong { request, .. }) => {
                let reply = lock().take(request);
                if let Some(reply) = reply {
                    reply.answer(Err(ToolsFault::FrameTooLong.error()));
                }
            }
            Ok(ToolHeard::Garbled) => {}
            Err(_) => break,
        }
    }
    let orphans = lock().close_off();
    link.close(worker);
    for reply in orphans {
        reply.answer(Err(ToolsFault::FolioGone.error()));
    }
}

/// **Retire a link a write broke** ([`ToolSendFault::Broken`]): part of a frame may be on it, so
/// nothing more is written there. Every request waiting on it is answered with `fault` — taken
/// before the link is closed, so its reader, hearing the end, finds none left to answer — and the
/// next request connects again.
fn retire(worker: &WorkerCtx, standing: &Live, fault: &ToolsFault) {
    let orphans = standing.held_requests().close_off();
    standing.link.close(worker);
    for reply in orphans {
        reply.answer(Err(fault.error()));
    }
}

/// **Write a registered request** on `standing`: the link back while it stands. A frame refused
/// as too long, before a byte of it was written, is answered so and the link kept; a write that
/// breaks the link retires it ([`retire`]).
fn write_request(worker: &WorkerCtx, standing: Live, request: u64, ask: ToolsAsk) -> Option<Live> {
    let (kind, body) = frame_of(ask);
    match standing
        .link
        .send(worker, &ToolFrame::new(kind, request, body))
    {
        Ok(()) => Some(standing),
        Err(ToolSendFault::TooLong) => {
            let reply = standing.held_requests().take(request);
            if let Some(reply) = reply {
                reply.answer(Err(ToolsFault::FrameTooLong.error()));
            }
            Some(standing)
        }
        Err(ToolSendFault::Broken(error)) => {
            retire(worker, &standing, &ToolsFault::of_broken_send(&error));
            None
        }
    }
}

/// **The link's worker**: connects when a request finds no link standing, sends each request under
/// a fresh request id, forwards cancellations, and closes the link when the session ends.
///
/// A request the client cancelled while it waited here is let go of unsent ([`McpReply::is_wanted`]),
/// before a connect and again after one. A request goes on the standing link only if it is
/// registered there before the link's reader has closed it ([`Waiting::register_unless_ended`]);
/// one that finds the link ended, never written, connects again like a request that finds no link
/// at all — and one a new link's reader has closed already is answered that Folio is gone. A
/// write that breaks the link — the request's or a cancellation's — retires it ([`retire`]); only
/// a frame refused as too long, before a byte of it was written, leaves it standing.
fn work(
    worker: &WorkerCtx,
    orders: &mpsc::Receiver<Order>,
    world: &Arc<dyn ToolsWorld>,
    endpoint: &str,
    credential: &HeldCredential,
) {
    let notifier: Arc<Mutex<Option<McpNotifier>>> = Arc::new(Mutex::new(None));
    let mut live: Option<Live> = None;
    let mut last_request = 0u64;
    while let Ok(order) = orders.recv() {
        match order {
            Order::Attach(told) => {
                *notifier.lock().unwrap_or_else(PoisonError::into_inner) = Some(told);
            }
            Order::Ask(key, ask, reply) => {
                if !reply.is_wanted() {
                    continue;
                }
                last_request += 1;
                let request = last_request;
                // The standing link takes the request if its reader has not closed it first; one
                // it gives back was never written, and connects again as one that finds no link.
                let reply = match live.take() {
                    Some(standing) => {
                        let registered = standing
                            .held_requests()
                            .register_unless_ended(key, request, reply);
                        match registered {
                            Ok(()) => {
                                live = write_request(worker, standing, request, ask);
                                continue;
                            }
                            Err(refused) => refused,
                        }
                    }
                    None => reply,
                };
                let standing = match connect(worker, world, endpoint, credential, &notifier) {
                    Ok(standing) => standing,
                    Err(fault) => {
                        reply.answer(Err(fault.error()));
                        continue;
                    }
                };
                if !reply.is_wanted() {
                    live = Some(standing);
                    continue;
                }
                let registered = standing
                    .held_requests()
                    .register_unless_ended(key, request, reply);
                match registered {
                    Ok(()) => live = write_request(worker, standing, request, ask),
                    // The new link's reader heard it end before the request was registered.
                    Err(refused) => refused.answer(Err(ToolsFault::FolioGone.error())),
                }
            }
            Order::Cancel(key) => {
                if let Some(standing) = live.take() {
                    let request = {
                        let mut waiting = standing.held_requests();
                        let request = waiting.request_of.remove(&key);
                        if let Some(request) = request {
                            // The loop has forgotten the request: this reply writes nothing.
                            drop(waiting.by_request.remove(&request));
                        }
                        request
                    };
                    let sent = request.map_or(Ok(()), |request| {
                        standing.link.send(
                            worker,
                            &ToolFrame::new(ToolFrameKind::Cancel, request, Vec::new()),
                        )
                    });
                    match sent {
                        Err(ToolSendFault::Broken(error)) => {
                            retire(worker, &standing, &ToolsFault::of_broken_send(&error));
                        }
                        Ok(()) | Err(ToolSendFault::TooLong) => live = Some(standing),
                    }
                }
            }
            Order::End => break,
        }
    }
    if let Some(standing) = live {
        standing.link.close(worker);
    }
}

/// **Make the link**: connect, say the hello, and start the link's reader.
fn connect(
    worker: &WorkerCtx,
    world: &Arc<dyn ToolsWorld>,
    endpoint: &str,
    credential: &HeldCredential,
    notifier: &Arc<Mutex<Option<McpNotifier>>>,
) -> Result<Live, ToolsFault> {
    let link = world
        .connect(worker, endpoint, &hello_of(credential))
        .map_err(ToolsFault::of_link)?;
    let live = Live {
        link: Arc::new(link),
        waiting: Arc::new(Mutex::new(Waiting::default())),
    };
    let link = Arc::clone(&live.link);
    let waiting = Arc::clone(&live.waiting);
    let notifier = Arc::clone(notifier);
    bt_platform::spawn_at_priority(
        "folio-mcp-pipe",
        bt_platform::ThreadPriority::Normal,
        move |reader| read_link(reader, &link, &waiting, &notifier),
    )
    .map_err(|_| {
        live.link.close(worker);
        ToolsFault::FolioNotRunning
    })?;
    Ok(live)
}

/// **Serve one MCP session** over `input` and `output` for the tools `environment` finds, through
/// `world`.
///
/// # Errors
///
/// When a thread the session needs cannot be started.
pub(crate) fn serve_tools(
    worker: &WorkerCtx,
    environment: ToolsEnvironment,
    input: impl io::BufRead,
    output: impl io::Write + Send + 'static,
    world: Arc<dyn ToolsWorld>,
) -> io::Result<()> {
    let info = |instructions: Option<String>| McpServerInfo {
        name: "folio",
        version: crate::version::VERSION,
        instructions,
    };
    match environment {
        ToolsEnvironment::Outside => {
            let fault = ToolsFault::OutsidePane;
            bt_mcp::serve_mcp(
                worker,
                input,
                output,
                info(Some(fault.sentence())),
                &NoTools(fault),
                &Spawner,
            )
        }
        ToolsEnvironment::Missing(variable) => {
            let fault = ToolsFault::VariableMissing(variable);
            bt_mcp::serve_mcp(
                worker,
                input,
                output,
                info(Some(fault.sentence())),
                &NoTools(fault),
                &Spawner,
            )
        }
        ToolsEnvironment::Present {
            credential,
            endpoint,
        } => {
            let (orders, worker_orders) = mpsc::channel();
            bt_platform::spawn_at_priority(
                "folio-mcp-link",
                bt_platform::ThreadPriority::Normal,
                move |link_worker| {
                    work(link_worker, &worker_orders, &world, &endpoint, &credential)
                },
            )?;
            let tools = LinkedTools {
                orders: Mutex::new(orders),
            };
            bt_mcp::serve_mcp(worker, input, output, info(None), &tools, &Spawner)
        }
    }
}

/// **The one line a malformed `folio mcp` command line is refused with** — constant: it never says
/// back what it was given, which a wrapper may have filled with the credential or the endpoint.
const NO_ARGUMENTS_LINE: &str = "folio mcp takes no arguments\n";

/// **Refuse a malformed command line**: its line said through `say`, and exit 2; `None` for a well
/// formed one.
fn refusal(call: Result<(), crate::cli::McpFault>, say: impl FnOnce(&[u8])) -> Option<i32> {
    match call {
        Ok(()) => None,
        Err(crate::cli::McpFault::ExtraArgument) => {
            say(NO_ARGUMENTS_LINE.as_bytes());
            Some(2)
        }
    }
}

/// **Rust's own exit code for a panic**: every `folio mcp` thread's panic ends the process with it.
const PANIC_EXIT_CODE: i32 = 101;

/// **A panic on any of the session's threads ends the process** — after the default hook's
/// message, on standard error — so the agent's client sees its server end and can start it again.
/// Unwound alone, a thread would leave a session without its reader (every request on its link
/// unanswered), its link worker or its writer, whose completion channel does not tell a panic from
/// its end. The run installs it; the session's tests keep the harness's hook.
fn end_the_process_on_a_panic() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        previous(info);
        std::process::exit(PANIC_EXIT_CODE);
    }));
}

/// **`folio mcp`'s whole run**: refuse a malformed line on standard error, or serve standard input
/// and output until standard input ends. 0 when the session ended, 1 when it could not run, 2 for
/// a malformed command line, 101 for a panic on any of its threads.
pub(crate) fn run_verb(call: Result<(), crate::cli::McpFault>) -> i32 {
    if let Some(code) = refusal(call, |line| {
        bt_platform::write_std_error(line);
    }) {
        return code;
    }
    end_the_process_on_a_panic();
    let (cap, pipe) = crate::tool_credential::tool_variables_of_this_process();
    let environment = environment_of(cap, pipe);
    let served = bt_platform::admission::enter_standalone_main("folio-mcp", |worker| {
        serve_tools(
            worker,
            environment,
            io::stdin().lock(),
            io::stdout(),
            Arc::new(Machine),
        )
    });
    match served {
        Ok(Ok(())) => 0,
        _ => 1,
    }
}

#[cfg(test)]
#[path = "mcp_server_tests.rs"]
mod tests;
