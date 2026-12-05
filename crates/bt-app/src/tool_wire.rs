//! **Folio's side of the tool endpoint: the pipe `folio mcp` talks to, as the running Folio holds
//! it** (MC1; 0.5.0 T-05-MCP-PANE-TOOLS; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`
//! §2 and §3; the client is `crate::mcp_server`, the transport `bt_platform::tool_pipe`).
//!
//! **Opened once, by the data directory's writer, beside the attention and launch endpoints**
//! ([`open`], called from `open_the_data_directorys_endpoints`). The endpoint's **name is minted on
//! the window thread**, waiting for nothing ([`bt_platform::tool_pipe::ToolPipeName::mint`]), and
//! recorded at once (`tool_credential::tool_endpoint_opened`), so every pane born from then on —
//! the restored session's among them — is told `FOLIO_TOOL_CAP` and `FOLIO_TOOL_PIPE`. The
//! listener is started on a worker of its own (`folio-tool-open`, through the thread door): the
//! window thread never waits for it. **For the moment between the two** a `folio mcp` that
//! connects finds nothing listening and answers that one request "Folio is not running"; its next
//! request connects again (`crate::mcp_server`, which reconnects per request). If the listener
//! cannot start, the name is withdrawn ([`crate::tool_credential::tool_endpoint_failed`]): panes
//! born after that have no tools, and the few already told have a name nothing answers at, which
//! is what their calls then say. The endpoint lives for the process's life, in a `static`, as its
//! two siblings do.
//!
//! **Each connection is two threads from the thread door** — `folio-tool-link` reads its frames,
//! `folio-tool-say` writes the answers the window hands it — so a pending read never holds up a
//! write. Neither touches the session registry or the tool face: **every frame is carried to the
//! window thread** ([`ToolInbound`], parked in a bounded inbox, the loop woken with
//! `AppEvent::ToolSpoke`), where both live, and the window's answers come back through a channel
//! that never waits ([`ToolEndpoint::say`]).
//!
//! **A call's action-log line is reserved before the call is parked** (the owner's packet Q11,
//! assumed): the reader asks `ActionLogFile::reserve_line` first, and the call reaches the window
//! with the log's answer — the slot, or the refusal, which the face answers `not_executed`,
//! `log_unavailable`, running nothing. No call reaches the face any other way.
//!
//! **Bounds** — every one a named constant: connections ([`MAX_TOOL_CONNECTIONS`]), calls in flight
//! on one connection ([`MAX_CALLS_IN_FLIGHT`]), frames waiting for the window
//! ([`TOOL_INBOX_BOUND`]). Past each, Folio says so at once on the link, before anything is
//! reserved or run.
//!
//! **What is never written anywhere**: the credential (it is digested on the reader and only its
//! verifier crosses to the window) and the endpoint's name.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};

use bt_platform::admission::WorkerCtx;
use bt_platform::tool_frame::{ToolFrame, ToolFrameKind, ToolHeard};
use bt_platform::tool_pipe::{ToolLink, ToolPipe, ToolPipeName};
use bt_workbench::session::{ToolCap, ToolVerifier};
use bt_workbench::tool_face::ToolListing;
use bt_workbench::tool_face::action_log::{LogSlot, LogUnavailable};
use bt_workbench::tool_face::source_envelope::{ContentBlock, ToolReply, WireValue};
use serde_json::{Map, Value};

use crate::action_log_file::ActionLogFile;

/// **The most connections the endpoint holds at once**: one `folio mcp` per agent pane, with room —
/// a link past it is let go before its hello, so a runaway client cannot hold a thread pair each.
pub(crate) const MAX_TOOL_CONNECTIONS: usize = 64;

/// **The most calls one connection may have in flight**: `folio mcp`'s own bound
/// (`bt_mcp::MAX_IN_FLIGHT`), so an honest client never meets it; a call past it is refused at once.
pub(crate) const MAX_CALLS_IN_FLIGHT: usize = 32;

/// **The most frames waiting for the window thread**: a turn's worth of every connection's
/// traffic many times over; a frame past it is answered *busy* at once and nothing of it runs.
pub(crate) const TOOL_INBOX_BOUND: usize = 256;

/// The wire's version, as the hello says it.
const TOOL_WIRE_VERSION: u64 = 1;

/// **A connection, as the window names it**: numbered by the endpoint, never reused in a process.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub(crate) struct LinkId(u64);

/// **One frame carried to the window thread.**
pub(crate) enum ToolInbound {
    /// The client's hello: the verifier of the credential it said, or `None` for one that is not a
    /// credential's spelling.
    Hello {
        link: LinkId,
        credential: Option<ToolVerifier>,
    },
    /// `tools/list`.
    List { link: LinkId, request: u64 },
    /// `tools/call`, with the log's answer to its line's reservation.
    Call {
        link: LinkId,
        request: u64,
        tool: String,
        arguments: WireValue,
        reservation: Result<LogSlot, LogUnavailable>,
    },
    /// The client cancelled a request.
    Cancel { link: LinkId, request: u64 },
    /// The connection ended: its peer went, or one of its threads closed it.
    Closed { link: LinkId },
}

/// **Why Folio's side answered a frame itself, before the window saw it** — a closed list, each
/// a word under `data.reason`, a code in JSON-RPC's server range and one sentence of fact.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum EndpointRefusal {
    /// More calls in flight on this connection than [`MAX_CALLS_IN_FLIGHT`].
    TooManyInFlight,
    /// More frames waiting for Folio than [`TOOL_INBOX_BOUND`].
    Busy,
    /// A call frame whose body is not `{"name": <string>, "arguments": <object>}`.
    UnreadableCall,
    /// A frame past the endpoint's bound.
    FrameTooLong,
}

impl EndpointRefusal {
    /// The word under `data.reason`.
    pub(crate) const fn word(self) -> &'static str {
        match self {
            Self::TooManyInFlight => "too_many_in_flight",
            Self::Busy => "busy",
            Self::UnreadableCall => "invalid_arguments",
            Self::FrameTooLong => "frame_too_long",
        }
    }

    /// The JSON-RPC code.
    const fn code(self) -> i64 {
        match self {
            Self::TooManyInFlight => -32_010,
            Self::Busy => -32_011,
            Self::UnreadableCall => -32_602,
            Self::FrameTooLong => -32_600,
        }
    }

    /// The sentence: a fact, nothing the caller sent.
    const fn sentence(self) -> &'static str {
        match self {
            Self::TooManyInFlight => "Too many calls are in flight on this connection.",
            Self::Busy => "Folio is busy; the call was not run.",
            Self::UnreadableCall => "Invalid arguments",
            Self::FrameTooLong => "The call or its answer is longer than Folio's endpoint carries.",
        }
    }

    /// The `answered` frame's body.
    pub(crate) fn body(self) -> Vec<u8> {
        error_body(self.code(), self.sentence(), Some(self.word()))
    }
}

/// One connection's write side, as the window reaches it.
struct LinkEnd {
    say: mpsc::Sender<ToolFrame>,
    in_flight: Arc<AtomicUsize>,
}

/// What the endpoint's threads and the window share.
struct Shared {
    inbox: Mutex<VecDeque<ToolInbound>>,
    links: Mutex<Links>,
    log: Option<ActionLogFile>,
    wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct Links {
    last: u64,
    open: HashMap<LinkId, LinkEnd>,
}

/// **The endpoint, as the window thread holds it**: what has arrived, and the road back.
#[derive(Clone)]
pub(crate) struct ToolEndpoint {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for ToolEndpoint {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("ToolEndpoint")
    }
}

/// The product's endpoint, listening for the process's life once its worker has started it.
static LISTENING: OnceLock<ToolPipe> = OnceLock::new();

/// **Open the tool endpoint for the data directory `directory`** — once, by its writer — with its
/// action log beside it in the same folder: the name minted and recorded now, the listener started
/// on its worker. `wake` is called on the endpoint's threads and must do nothing but nudge the loop.
/// `None` when no name can be minted here (no logon session, a socket path too long, a platform
/// with no endpoint): then no pane is told one, which is where every machine was before.
pub(crate) fn open(
    directory: &Path,
    wake: impl Fn() + Send + Sync + 'static,
) -> Option<ToolEndpoint> {
    let name = ToolPipeName::mint(directory).ok()?;
    let told: &'static str = Box::leak(name.as_str().to_owned().into_boxed_str());
    // A log that cannot start leaves `None`: every call is then refused for want of a line.
    let log = ActionLogFile::start(directory.to_path_buf()).ok();
    let endpoint = ToolEndpoint::new(log, wake);
    if !crate::tool_credential::tool_endpoint_opened(told) {
        // A second open in one process: the first stands, and this one is not opened.
        return None;
    }
    let shared = Arc::clone(&endpoint.shared);
    let started = bt_platform::spawn_at_priority(
        "folio-tool-open",
        bt_platform::ThreadPriority::Normal,
        move |worker| start_listening(worker, name, shared),
    );
    if started.is_err() {
        crate::tool_credential::tool_endpoint_failed();
    }
    Some(endpoint)
}

/// **The opener's body**: start the listener under the name the panes were told, and keep it for
/// the process's life — or, refused, withdraw the name from every later birth.
fn start_listening(worker: &WorkerCtx, name: ToolPipeName, shared: Arc<Shared>) {
    match ToolPipe::start_named(worker, name, move |link| accept(&shared, link)) {
        // Only one opener ever runs (`tool_endpoint_opened` admits one name), so the cell is
        // empty here.
        Ok(pipe) => {
            let _ = LISTENING.set(pipe);
        }
        Err(_) => crate::tool_credential::tool_endpoint_failed(),
    }
}

impl ToolEndpoint {
    /// **An endpoint's window side**, before any link: its log, and the loop's wake.
    pub(crate) fn new(log: Option<ActionLogFile>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            shared: Arc::new(Shared {
                inbox: Mutex::new(VecDeque::new()),
                links: Mutex::new(Links::default()),
                log,
                wake: Box::new(wake),
            }),
        }
    }

    /// **A client connected** — handed over by a test's own listener, as the product's listener
    /// hands it ([`open`]): given its two threads, or let go at once past [`MAX_TOOL_CONNECTIONS`].
    #[cfg(test)]
    pub(crate) fn accept(&self, link: ToolLink) {
        accept(&self.shared, link);
    }

    /// **Everything that has arrived** since the window last looked, oldest first.
    pub(crate) fn take(&self) -> Vec<ToolInbound> {
        lock(&self.shared.inbox).drain(..).collect()
    }

    /// **Frame `frame` to connection `link`** — handed to its writer; never waits. `false` when the
    /// connection is gone.
    pub(crate) fn say(&self, link: LinkId, frame: ToolFrame) -> bool {
        let Some(say) = self.writer_of(link) else {
            return false;
        };
        say.send(frame).is_ok()
    }

    /// Connection `link`'s writer's channel, while the connection stands.
    fn writer_of(&self, link: LinkId) -> Option<mpsc::Sender<ToolFrame>> {
        lock(&self.shared.links)
            .open
            .get(&link)
            .map(|end| end.say.clone())
    }

    /// **A call of `link`'s answered**: one less in flight there.
    pub(crate) fn call_settled(&self, link: LinkId) {
        if let Some(end) = lock(&self.shared.links).open.get(&link) {
            let _ = end
                .in_flight
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1));
        }
    }

    /// **Let connection `link` go**: its writer says what it holds, then closes the link, and its
    /// reader hears the end. Asked for a refused hello, and when the window has heard the end.
    pub(crate) fn hang_up(&self, link: LinkId) {
        lock(&self.shared.links).open.remove(&link);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The listener's hand-over of one client (see [`ToolEndpoint::accept`]).
fn accept(shared: &Arc<Shared>, link: ToolLink) {
    let link = Arc::new(link);
    let (say, said) = mpsc::channel::<ToolFrame>();
    let in_flight = Arc::new(AtomicUsize::new(0));
    let id = {
        let mut links = lock(&shared.links);
        if links.open.len() >= MAX_TOOL_CONNECTIONS {
            // Let go before its hello: the link's handle closes with it, and the client hears the
            // end.
            return;
        }
        links.last += 1;
        let id = LinkId(links.last);
        links.open.insert(
            id,
            LinkEnd {
                say: say.clone(),
                in_flight: Arc::clone(&in_flight),
            },
        );
        id
    };
    let writer = {
        let link = Arc::clone(&link);
        bt_platform::spawn_at_priority(
            "folio-tool-say",
            bt_platform::ThreadPriority::Normal,
            move |worker| write_link(worker, &link, &said),
        )
    };
    if writer.is_err() {
        lock(&shared.links).open.remove(&id);
        return;
    }
    let reader = {
        let shared = Arc::clone(shared);
        let link = Arc::clone(&link);
        bt_platform::spawn_at_priority(
            "folio-tool-link",
            bt_platform::ThreadPriority::Normal,
            move |worker| read_link(worker, &shared, id, &link, &say, &in_flight),
        )
    };
    if reader.is_err() {
        // The writer ends once its sender is gone, and closes the link.
        lock(&shared.links).open.remove(&id);
    }
}

/// **A connection's writer**: each frame the window hands it, whole, in order; on a write that
/// fails — the frame refused as too long excepted — the link carries nothing more. When the window
/// lets the connection go it ends, closing the link.
fn write_link(worker: &WorkerCtx, link: &ToolLink, said: &mpsc::Receiver<ToolFrame>) {
    while let Ok(frame) = said.recv() {
        match link.send(worker, &frame) {
            Ok(()) => {}
            Err(bt_platform::tool_frame::ToolSendFault::TooLong) => {
                let refused = ToolFrame::new(
                    frame.kind,
                    frame.request,
                    EndpointRefusal::FrameTooLong.body(),
                );
                if link.send(worker, &refused).is_err() {
                    break;
                }
            }
            Err(bt_platform::tool_frame::ToolSendFault::Broken(_)) => break,
        }
    }
    link.close(worker);
}

/// **A connection's reader**: every frame carried to the window — the hello first and once, a
/// call only after its line's reservation — until the link ends, which it says once.
fn read_link(
    worker: &WorkerCtx,
    shared: &Arc<Shared>,
    id: LinkId,
    link: &ToolLink,
    say: &mpsc::Sender<ToolFrame>,
    in_flight: &Arc<AtomicUsize>,
) {
    let mut greeted = false;
    while let Ok(heard) = link.receive(worker) {
        let frame = match heard {
            ToolHeard::Frame(frame) => frame,
            ToolHeard::TooLong { kind, request } => {
                if greeted && kind == ToolFrameKind::Call {
                    let _ = say.send(ToolFrame::new(
                        ToolFrameKind::Answered,
                        request,
                        EndpointRefusal::FrameTooLong.body(),
                    ));
                    continue;
                }
                break;
            }
            ToolHeard::Garbled => break,
        };
        match (greeted, frame.kind) {
            (false, ToolFrameKind::Hello) => {
                greeted = true;
                let credential = credential_of(&frame.body);
                park(
                    shared,
                    ToolInbound::Hello {
                        link: id,
                        credential,
                    },
                );
            }
            (true, ToolFrameKind::List) => {
                if !park_bounded(
                    shared,
                    ToolInbound::List {
                        link: id,
                        request: frame.request,
                    },
                ) {
                    let _ = say.send(ToolFrame::new(
                        ToolFrameKind::Listed,
                        frame.request,
                        EndpointRefusal::Busy.body(),
                    ));
                }
            }
            (true, ToolFrameKind::Call) => {
                carry_call(shared, id, frame.request, &frame.body, say, in_flight);
            }
            (true, ToolFrameKind::Cancel) => {
                park(
                    shared,
                    ToolInbound::Cancel {
                        link: id,
                        request: frame.request,
                    },
                );
            }
            // A second hello, a frame before the hello, or one only a server says: not this
            // wire's conversation, and the connection ends.
            _ => break,
        }
    }
    link.close(worker);
    park(shared, ToolInbound::Closed { link: id });
}

/// **A call heard**: refused at once past the connection's bound or when its body cannot be read;
/// otherwise its line is reserved, and the call goes to the window with the log's answer.
fn carry_call(
    shared: &Arc<Shared>,
    link: LinkId,
    request: u64,
    body: &[u8],
    say: &mpsc::Sender<ToolFrame>,
    in_flight: &Arc<AtomicUsize>,
) {
    let refuse = |refusal: EndpointRefusal| {
        let _ = say.send(ToolFrame::new(
            ToolFrameKind::Answered,
            request,
            refusal.body(),
        ));
    };
    let Some((tool, arguments)) = call_of(body) else {
        refuse(EndpointRefusal::UnreadableCall);
        return;
    };
    if in_flight.fetch_add(1, Ordering::AcqRel) >= MAX_CALLS_IN_FLIGHT {
        in_flight.fetch_sub(1, Ordering::AcqRel);
        refuse(EndpointRefusal::TooManyInFlight);
        return;
    }
    let pending = Arc::new(Mutex::new(Some(PendingCall {
        link,
        request,
        tool,
        arguments,
        say: say.clone(),
        in_flight: Arc::clone(in_flight),
    })));
    let reserved = match &shared.log {
        Some(log) => {
            let shared = Arc::clone(shared);
            let pending = Arc::clone(&pending);
            log.reserve_line(move |reservation| {
                if let Some(call) = lock(&pending).take() {
                    call.park(&shared, reservation);
                }
            })
        }
        None => Err(LogUnavailable),
    };
    // Refused before the writer took the reservation: the answer is never called, and the call
    // goes on with the refusal — the face answers it, and nothing runs.
    if let Err(refused) = reserved
        && let Some(call) = lock(&pending).take()
    {
        call.park(shared, Err(refused));
    }
}

/// A call between its frame and the window: what it carries, and the road to refuse it.
struct PendingCall {
    link: LinkId,
    request: u64,
    tool: String,
    arguments: WireValue,
    say: mpsc::Sender<ToolFrame>,
    in_flight: Arc<AtomicUsize>,
}

impl PendingCall {
    /// Parked for the window with the log's answer — or, with no room, refused *busy*: its slot
    /// let go (writing nothing) and nothing run.
    fn park(self, shared: &Arc<Shared>, reservation: Result<LogSlot, LogUnavailable>) {
        let Self {
            link,
            request,
            tool,
            arguments,
            say,
            in_flight,
        } = self;
        let call = ToolInbound::Call {
            link,
            request,
            tool,
            arguments,
            reservation,
        };
        if !park_bounded(shared, call) {
            in_flight.fetch_sub(1, Ordering::AcqRel);
            let _ = say.send(ToolFrame::new(
                ToolFrameKind::Answered,
                request,
                EndpointRefusal::Busy.body(),
            ));
        }
    }
}

/// Into the inbox whatever its length — a hello, a cancellation, an end, each owed its handling —
/// and the loop woken.
fn park(shared: &Arc<Shared>, inbound: ToolInbound) {
    lock(&shared.inbox).push_back(inbound);
    (shared.wake)();
}

/// Into the inbox if it has room ([`TOOL_INBOX_BOUND`]); `false` without, and nothing parked.
fn park_bounded(shared: &Arc<Shared>, inbound: ToolInbound) -> bool {
    {
        let mut inbox = lock(&shared.inbox);
        if inbox.len() >= TOOL_INBOX_BOUND {
            return false;
        }
        inbox.push_back(inbound);
    }
    (shared.wake)();
    true
}

/// **The hello's credential, digested**: `{"wire":1,"credential":"<FOLIO_TOOL_CAP>"}`, or `None`.
/// The raw value goes no further than this function.
fn credential_of(body: &[u8]) -> Option<ToolVerifier> {
    let Ok(Value::Object(hello)) = serde_json::from_slice::<Value>(body) else {
        return None;
    };
    if hello.get("wire").and_then(Value::as_u64) != Some(TOOL_WIRE_VERSION) {
        return None;
    }
    let credential = ToolCap::parse(hello.get("credential")?.as_str()?)?;
    Some(crate::tool_credential::verifier_of(credential))
}

/// **A call frame's body**: `{"name": <string>, "arguments": <object or absent>}`.
fn call_of(body: &[u8]) -> Option<(String, WireValue)> {
    let Ok(Value::Object(mut call)) = serde_json::from_slice::<Value>(body) else {
        return None;
    };
    let Some(Value::String(name)) = call.remove("name") else {
        return None;
    };
    let arguments = match call.remove("arguments") {
        None | Some(Value::Null) => WireValue::Null,
        Some(arguments @ Value::Object(_)) => wire_of(arguments),
        Some(_) => return None,
    };
    Some((name, arguments))
}

/// **A decoded JSON value as the face reads it.**
pub(crate) fn wire_of(value: Value) -> WireValue {
    match value {
        Value::Null => WireValue::Null,
        Value::Bool(value) => WireValue::Bool(value),
        Value::Number(number) => number.as_i64().map_or_else(
            || WireValue::Number(number.as_f64().unwrap_or(f64::NAN)),
            WireValue::Integer,
        ),
        Value::String(text) => WireValue::Text(text),
        Value::Array(items) => WireValue::Array(items.into_iter().map(wire_of).collect()),
        Value::Object(members) => WireValue::Object(
            members
                .into_iter()
                .map(|(key, value)| (key, wire_of(value)))
                .collect(),
        ),
    }
}

/// **An error object's body**: `{"error":{"code":…,"message":…,"data":{"reason":…}}}`.
fn error_body(code: i64, message: &str, reason: Option<&str>) -> Vec<u8> {
    let mut error = Map::new();
    error.insert("code".to_owned(), Value::from(code));
    error.insert("message".to_owned(), Value::String(message.to_owned()));
    if let Some(reason) = reason {
        let mut data = Map::new();
        data.insert("reason".to_owned(), Value::String(reason.to_owned()));
        error.insert("data".to_owned(), Value::Object(data));
    }
    let mut body = Map::new();
    body.insert("error".to_owned(), Value::Object(error));
    Value::Object(body).to_string().into_bytes()
}

/// **The face's reply as the `answered` frame's body**: the MCP `result` — its content blocks and
/// `isError` — or the JSON-RPC `error`. The envelope's text is the face's, one line, unchanged.
pub(crate) fn reply_body(reply: &ToolReply) -> Vec<u8> {
    match reply {
        ToolReply::Error(error) => error_body(error.code, error.message, None),
        ToolReply::Result(result) => {
            let content = result
                .content
                .iter()
                .map(|block| {
                    let mut item = Map::new();
                    match block {
                        ContentBlock::Text(text) => {
                            item.insert("type".to_owned(), Value::String("text".to_owned()));
                            item.insert("text".to_owned(), Value::String(text.clone()));
                        }
                        ContentBlock::Image { data, mime_type } => {
                            item.insert("type".to_owned(), Value::String("image".to_owned()));
                            item.insert("data".to_owned(), Value::String(data.clone()));
                            item.insert("mimeType".to_owned(), Value::String(mime_type.clone()));
                        }
                    }
                    Value::Object(item)
                })
                .collect();
            let mut answer = Map::new();
            answer.insert("content".to_owned(), Value::Array(content));
            answer.insert("isError".to_owned(), Value::Bool(result.is_error));
            let mut body = Map::new();
            body.insert("result".to_owned(), Value::Object(answer));
            Value::Object(body).to_string().into_bytes()
        }
    }
}

/// **`tools/list`'s answer as the `listed` frame's body**: each tool's name, description, input
/// schema and the `readOnlyHint` Folio derives from its own class.
pub(crate) fn listing_body(listing: &[ToolListing]) -> Vec<u8> {
    let tools = listing
        .iter()
        .map(|tool| {
            let mut item = Map::new();
            item.insert("name".to_owned(), Value::String(tool.name.to_owned()));
            item.insert(
                "description".to_owned(),
                Value::String(tool.description.to_owned()),
            );
            item.insert(
                "inputSchema".to_owned(),
                serde_json::from_str(tool.input_schema).unwrap_or(Value::Null),
            );
            let mut annotations = Map::new();
            annotations.insert("readOnlyHint".to_owned(), Value::Bool(tool.read_only_hint));
            item.insert("annotations".to_owned(), Value::Object(annotations));
            Value::Object(item)
        })
        .collect();
    let mut result = Map::new();
    result.insert("tools".to_owned(), Value::Array(tools));
    let mut body = Map::new();
    body.insert("result".to_owned(), Value::Object(result));
    Value::Object(body).to_string().into_bytes()
}
