//! **Folio's side of the tool endpoint: the pipe `folio mcp` talks to, as the running Folio holds
//! it** (MC1; 0.5.0 T-05-MCP-PANE-TOOLS; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md`
//! §2 and §3; the client is `crate::mcp_server`, the transport `bt_platform::tool_pipe`).
//!
//! **Opened once, by the data directory's writer, beside the attention and launch endpoints**
//! ([`open`], called from `open_the_data_directorys_endpoints`). The endpoint's **name is made
//! from the data directory's claim** before the loop (`persist::settle_storage_tool_name`,
//! [`bt_platform::tool_pipe::ToolPipeName::of_claim`]: the claim's tag, no file asked) and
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
//! **Bounds** — every one a named constant, each answered as it really is:
//!
//! - connections ([`MAX_TOOL_CONNECTIONS`]): a link past it is let go before its hello, with no
//!   frame — the client hears the connection end. A connection keeps its place until the window
//!   has heard it end, a refused one included, so the bound is on live thread pairs;
//! - calls outstanding on one connection ([`MAX_CALLS_IN_FLIGHT`]): a call past it is answered
//!   `too_many_in_flight` at once, before anything is reserved, and the connection goes on;
//! - frames waiting for the window ([`TOOL_INBOX_BOUND`]): a `list` past it is answered `busy` at
//!   once; a call meets the bound when its reservation comes back, and is then answered `busy`,
//!   its slot let go writing nothing and nothing run. The control traffic — one hello and one end
//!   per connection, one cancel per outstanding call (a cancel of anything else is let go) — is
//!   bounded by those two counts instead, so it is never dropped. The configuration roots the
//!   window asks ([`ToolEndpoint::resolve_roots`]) are parked the same way: at most one answer per
//!   call or grant answer the window holds for them.
//!
//! **What is never written anywhere**: the credential (it is digested on the reader and only its
//! verifier crosses to the window) and the endpoint's name.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError, mpsc};

use bt_platform::admission::WorkerCtx;
use bt_platform::tool_frame::{ToolFrame, ToolFrameKind, ToolHeard};
use bt_platform::tool_pipe::{ToolLink, ToolPipe, ToolPipeName};
use bt_workbench::grant::ConfigRoot;
use bt_workbench::session::{ToolCap, ToolVerifier};
use bt_workbench::tool_face::PublishedTool;
use bt_workbench::tool_face::action_log::{LogSlot, LogUnavailable};
use bt_workbench::tool_face::source_envelope::{ContentBlock, ToolReply, WireValue};
use serde_json::{Map, Value};

use crate::action_log_file::ActionLogFile;

/// **The most connections the endpoint holds at once**: one `folio mcp` per agent pane, with room —
/// a link past it is let go before its hello, so a runaway client cannot hold a thread pair each.
pub(crate) const MAX_TOOL_CONNECTIONS: usize = 64;

/// **The most calls one connection may have in flight**: `folio mcp`'s own bound
/// (`bt_mcp::MAX_IN_FLIGHT`), so an honest client never meets it; a call past it is refused at once,
/// before anything is reserved.
pub(crate) const MAX_CALLS_IN_FLIGHT: usize = 32;

/// **The most lists and calls waiting for the window thread**: a turn's worth of every connection's
/// traffic many times over; one past it is answered *busy* and nothing of it runs (a call's only
/// after its reservation came back, its slot let go).
pub(crate) const TOOL_INBOX_BOUND: usize = 256;

/// **The most configuration-root workers running at once** (the resolver lane): a cancelled
/// call's slot is let go at once, but its worker may still be blocked on the file system, so the
/// workers are bounded on their own. An ask past the bound is answered at once with every root
/// unresolved — its call refused `root_moved`, never admitted — and diagnostics says so.
pub(crate) const MAX_RESOLVERS: usize = MAX_CALLS_IN_FLIGHT;

/// **A test's own resolver for the configuration roots**, standing in for [`resolve_root`]
/// (`ToolEndpoint::new_resolving`, a test door); the product has none and asks [`resolve_root`].
type Resolver = Arc<dyn Fn(&WorkerCtx, &str) -> Option<ConfigRoot> + Send + Sync>;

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
        /// The instance it was carried as ([`Outstanding`]).
        instance: u64,
        tool: String,
        arguments: WireValue,
        reservation: Result<LogSlot, LogUnavailable>,
    },
    /// The client cancelled a request — the call it was outstanding as, `instance`.
    Cancel {
        link: LinkId,
        request: u64,
        instance: u64,
    },
    /// The connection ended: its peer went, or one of its threads closed it.
    Closed { link: LinkId },
    /// **The file of an agent's page, asked of the disk under `ticket`**
    /// ([`ToolEndpoint::resolve_page`]): its final path, or why there is none.
    PageResolved {
        ticket: u64,
        canonical: std::io::Result<PathBuf>,
    },
    /// **The configuration roots the window asked under `ticket`**
    /// ([`ToolEndpoint::resolve_roots`]), each as its hook spelled it with the file system's
    /// answer: the canonical root, or `None` for one that does not resolve.
    RootsResolved {
        ticket: u64,
        roots: Vec<(String, Option<ConfigRoot>)>,
    },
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

/// **What a connection's writer is handed**: a frame to write, or the end — after which it
/// writes nothing more and closes the link from its worker.
enum Say {
    Frame(ToolFrame),
    End,
}

/// **The requests a connection has outstanding** — each call carried and not yet answered, at
/// most [`MAX_CALLS_IN_FLIGHT`] — and which of them a cancel was already carried for: a cancel is
/// carried once, and only for a request that is outstanding, so control traffic is bounded by the
/// same count as the calls.
///
/// **Each call carried is an instance** (Codex's part-2 r2 review, P2-7): a request id names the
/// call it was carried with only while that call is outstanding, and the cancel and the window's
/// questions carry the instance — so a cancel of a call already let go never reaches a later call
/// that reuses its id.
#[derive(Default)]
struct Outstanding {
    /// Each outstanding request, with the instance it was carried as.
    calls: std::collections::HashMap<u64, u64>,
    /// The outstanding requests a cancel was carried for.
    cancelled: std::collections::HashSet<u64>,
    /// **The cancels the window has not taken yet** (Codex's part-2 r3 review, P2-7): one slot
    /// per outstanding call, never a queue — a cancel of a call let go before the window took it
    /// goes with the call ([`Self::let_go`]), so a stalled window holds at most one per call.
    untaken: std::collections::HashSet<u64>,
    /// The instance the next call carried is.
    next_instance: u64,
}

impl Outstanding {
    /// **Call `request` carried**: its instance, or `None` past the bound or for an id this
    /// connection has outstanding already (no second call to carry).
    fn carry(&mut self, request: u64) -> Option<u64> {
        if self.calls.len() >= MAX_CALLS_IN_FLIGHT || self.calls.contains_key(&request) {
            return None;
        }
        let instance = self.next_instance;
        self.next_instance += 1;
        self.calls.insert(request, instance);
        Some(instance)
    }

    /// **A cancel of `request`**, kept for the window while that call is outstanding: whether it
    /// is new (the first cancel of that call), which is when the window is woken for it.
    fn cancel(&mut self, request: u64) -> bool {
        if !self.calls.contains_key(&request) || !self.cancelled.insert(request) {
            return false;
        }
        self.untaken.insert(request);
        true
    }

    /// **The cancels kept for the window**, each with the instance it cancels, taken.
    fn take_cancels(&mut self) -> Vec<(u64, u64)> {
        let mut taken: Vec<(u64, u64)> = self
            .untaken
            .drain()
            .filter_map(|request| Some((request, *self.calls.get(&request)?)))
            .collect();
        taken.sort_unstable();
        taken
    }

    /// **Call `request`, as `instance`, is outstanding no more** — nothing for any other instance.
    fn let_go(&mut self, request: u64, instance: u64) {
        if self.is(request, instance) {
            self.calls.remove(&request);
            self.cancelled.remove(&request);
            self.untaken.remove(&request);
        }
    }

    /// Whether `request` is outstanding as `instance`.
    fn is(&self, request: u64, instance: u64) -> bool {
        self.calls.get(&request) == Some(&instance)
    }
}

/// One connection's write side and its outstanding requests, as the window reaches them. The
/// entry stands — counted against [`MAX_TOOL_CONNECTIONS`] — until the window has heard the
/// connection's end ([`ToolEndpoint::forget`]), so a connection let go still holds its place
/// until its threads are done with it.
struct LinkEnd {
    say: mpsc::Sender<Say>,
    outstanding: Arc<Mutex<Outstanding>>,
}

/// What the endpoint's threads and the window share.
struct Shared {
    inbox: Mutex<VecDeque<ToolInbound>>,
    links: Mutex<Links>,
    log: Option<ActionLogFile>,
    wake: Box<dyn Fn() + Send + Sync>,
    /// The resolver lane: how a root is asked, and how many workers ask now
    /// ([`MAX_RESOLVERS`]).
    resolver: Option<Resolver>,
    resolving: AtomicUsize,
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
    // Named from the data directory's claim before the loop (`persist::settle_storage_tool_name`):
    // nothing is asked of the file system here.
    let name = crate::persist::storage_tool_name()?;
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
        Self::with_resolver(log, wake, None)
    }

    /// [`Self::new`], its roots asked of `resolver` — a test's, which it can hold back.
    #[cfg(test)]
    pub(crate) fn new_resolving(
        log: Option<ActionLogFile>,
        wake: impl Fn() + Send + Sync + 'static,
        resolver: impl Fn(&WorkerCtx, &str) -> Option<ConfigRoot> + Send + Sync + 'static,
    ) -> Self {
        Self::with_resolver(log, wake, Some(Arc::new(resolver)))
    }

    fn with_resolver(
        log: Option<ActionLogFile>,
        wake: impl Fn() + Send + Sync + 'static,
        resolver: Option<Resolver>,
    ) -> Self {
        Self {
            shared: Arc::new(Shared {
                inbox: Mutex::new(VecDeque::new()),
                links: Mutex::new(Links::default()),
                log,
                wake: Box::new(wake),
                resolver,
                resolving: AtomicUsize::new(0),
            }),
        }
    }

    /// How many messages wait for the window.
    #[cfg(test)]
    pub(crate) fn inbox_len(&self) -> usize {
        lock(&self.shared.inbox).len()
    }

    /// How many configuration-root workers run now.
    #[cfg(test)]
    pub(crate) fn resolvers_running(&self) -> usize {
        self.shared.resolving.load(Ordering::SeqCst)
    }

    /// **Resolve the configuration roots `spelled` on a worker** (`folio-config-root`; the note's
    /// §5, *the canonical root*) for the call or grant answer the window holds under `ticket`:
    /// each folder opened and asked for its final path through
    /// `bt_platform::config_root::resolve_config_root`, which touches the file system and so is
    /// never asked on the window thread. Returns at once; the answer is parked
    /// ([`ToolInbound::RootsResolved`]) and the loop woken. Every ask is answered exactly once: a
    /// worker that cannot start, or one that ends without answering, answers every root
    /// unresolved — and a root that does not resolve refuses its call `root_moved`, never admits it.
    /// The workers are a bounded lane ([`MAX_RESOLVERS`]): each holds its place until it ends,
    /// whether or not its call is still waiting, and an ask past the bound is answered at once.
    pub(crate) fn resolve_roots(&self, ticket: u64, spelled: Vec<String>) {
        let Some(place) = LanePlace::take(&self.shared) else {
            crate::diagnostics::stderr_line(
                "BT_TOOLS every configuration-root worker is busy; the call is refused".to_owned(),
            );
            // Its drop answers every root unresolved.
            drop(RootsAnswer {
                shared: Arc::clone(&self.shared),
                ticket,
                spelled,
                answered: false,
                _place: None,
            });
            return;
        };
        let answer = RootsAnswer {
            shared: Arc::clone(&self.shared),
            ticket,
            spelled,
            answered: false,
            _place: Some(place),
        };
        let started = bt_platform::spawn_at_priority(
            "folio-config-root",
            bt_platform::ThreadPriority::Normal,
            move |worker| answer.resolve(worker),
        );
        if started.is_err() {
            crate::diagnostics::stderr_line(
                "BT_TOOLS a configuration root's worker did not start; its call is refused"
                    .to_owned(),
            );
        }
    }

    /// **A place in the resolver lane for an agent's page**, taken before its pane is made
    /// (Codex's part-2 r2 review, P2-5): `None` when every place is taken, and the open is then
    /// refused as a scheduling matter — no seat split, no file asked, no disk answer invented.
    pub(crate) fn page_place(&self) -> Option<PagePlace> {
        LanePlace::take(&self.shared).map(PagePlace)
    }

    /// **Ask the disk for the final path of `path`, the file of an agent's page** (`pane_open`
    /// of a page; Codex's part-2 review, P2-5) on a worker in the place `place` holds in the
    /// bounded lane the configuration roots share: `canonicalize` touches the file system and is
    /// never asked on the window thread. Returns at once; once the worker runs, its answer is
    /// parked ([`ToolInbound::PageResolved`]) and the loop woken, exactly once — an error when it
    /// ends without answering. **A worker that cannot start is the caller's to say** (Codex's
    /// part-2 r3 review, P2-3): `Err` with why, nothing parked, the place given back — no disk
    /// was asked, so no disk's answer is made up for it.
    pub(crate) fn resolve_page(
        &self,
        ticket: u64,
        path: PathBuf,
        place: PagePlace,
    ) -> std::io::Result<()> {
        let answer = PageAnswer {
            shared: Arc::clone(&self.shared),
            ticket,
            answered: false,
            ran: false,
            _place: place.0,
        };
        #[cfg(test)]
        if FAIL_NEXT_PAGE_WORKER.with(|fail| fail.replace(false)) {
            drop(answer);
            return Err(std::io::Error::other("the test refused this worker"));
        }
        bt_platform::spawn_at_priority(
            "folio-page-file",
            bt_platform::ThreadPriority::Normal,
            move |worker| {
                let mut answer = answer;
                answer.ran = true;
                answer.park(resolve_page(worker, &path));
            },
        )
        .map(drop)
    }

    /// **The next page worker asked for on this thread does not start** — a test's stand-in for a
    /// system that refused the thread.
    #[cfg(test)]
    pub(crate) fn fail_the_next_page_worker() {
        FAIL_NEXT_PAGE_WORKER.with(|fail| fail.set(true));
    }

    /// **A line that is no call's** — a download's (`ToolFace::download_line`) — reserved and
    /// completed in one order to the log's writer, without waiting: the writer answers the
    /// reservation on its own thread and the line is completed there. A log the endpoint has none
    /// of, or one that refuses the reservation, writes nothing, and diagnostics says so once.
    pub(crate) fn log_line(&self, line: String) {
        let Some(log) = &self.shared.log else {
            return;
        };
        let reserved = log.reserve_line(move |slot| match slot {
            Ok(slot) => slot.complete(line),
            Err(_) => crate::diagnostics::stderr_line(
                "BT_TOOLS an action-log line that is no call's was not reserved".to_owned(),
            ),
        });
        if reserved.is_err() {
            crate::diagnostics::stderr_line(
                "BT_TOOLS an action-log line that is no call's was not reserved".to_owned(),
            );
        }
    }

    /// **A client connected** — handed over by a test's own listener, as the product's listener
    /// hands it ([`open`]): given its two threads, or let go at once past [`MAX_TOOL_CONNECTIONS`].
    #[cfg(test)]
    pub(crate) fn accept(&self, link: ToolLink) {
        accept(&self.shared, link);
    }

    /// **Everything that has arrived** since the window last looked, oldest first — and then the
    /// cancels each connection keeps for its outstanding calls (`Outstanding::take_cancels`),
    /// after the calls they may cancel.
    pub(crate) fn take(&self) -> Vec<ToolInbound> {
        let mut taken: Vec<ToolInbound> = lock(&self.shared.inbox).drain(..).collect();
        let links = lock(&self.shared.links);
        let mut ids: Vec<&LinkId> = links.open.keys().collect();
        ids.sort_unstable();
        for id in ids {
            let end = &links.open[id];
            for (request, instance) in lock(&end.outstanding).take_cancels() {
                taken.push(ToolInbound::Cancel {
                    link: *id,
                    request,
                    instance,
                });
            }
        }
        taken
    }

    /// How many cancels the connections keep for the window, untaken.
    #[cfg(test)]
    pub(crate) fn untaken_cancels(&self) -> usize {
        lock(&self.shared.links)
            .open
            .values()
            .map(|end| lock(&end.outstanding).untaken.len())
            .sum()
    }

    /// **Frame `frame` to connection `link`** — handed to its writer; never waits. `false` when the
    /// connection is gone.
    pub(crate) fn say(&self, link: LinkId, frame: ToolFrame) -> bool {
        let Some(say) = self.writer_of(link) else {
            return false;
        };
        say.send(Say::Frame(frame)).is_ok()
    }

    /// Connection `link`'s writer's channel, while the connection stands.
    fn writer_of(&self, link: LinkId) -> Option<mpsc::Sender<Say>> {
        lock(&self.shared.links)
            .open
            .get(&link)
            .map(|end| end.say.clone())
    }

    /// **Call `request` of `link` answered**: it is outstanding no more, and a cancel for it from
    /// now on is not carried.
    pub(crate) fn call_settled(&self, link: LinkId, request: u64) {
        if let Some(end) = lock(&self.shared.links).open.get(&link) {
            let mut outstanding = lock(&end.outstanding);
            outstanding.calls.remove(&request);
            outstanding.cancelled.remove(&request);
        }
    }

    /// **Whether call `request` of `link` is outstanding as `instance`** — carried as that
    /// instance, its answer not yet given.
    pub(crate) fn is_outstanding(&self, link: LinkId, request: u64, instance: u64) -> bool {
        lock(&self.shared.links)
            .open
            .get(&link)
            .is_some_and(|end| lock(&end.outstanding).is(request, instance))
    }

    /// **End connection `link` from Folio's side** (a refused hello): its writer says what it
    /// holds, then closes the link from its worker, and the reader hears the end and says it. The
    /// connection keeps its place until the window has heard that end ([`Self::forget`]).
    pub(crate) fn hang_up(&self, link: LinkId) {
        if let Some(say) = self.writer_of(link) {
            let _ = say.send(Say::End);
        }
    }

    /// **The window heard connection `link` end**: its writer is told to end, and its place is
    /// given up.
    pub(crate) fn forget(&self, link: LinkId) {
        if let Some(end) = lock(&self.shared.links).open.remove(&link) {
            let _ = end.say.send(Say::End);
        }
    }

    /// How many connections hold a place.
    #[cfg(test)]
    pub(crate) fn connections(&self) -> usize {
        lock(&self.shared.links).open.len()
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The listener's hand-over of one client: [`open`]'s listener's, or a test's through
/// `ToolEndpoint::accept`.
fn accept(shared: &Arc<Shared>, link: ToolLink) {
    let link = Arc::new(link);
    let (say, said) = mpsc::channel::<Say>();
    let outstanding = Arc::new(Mutex::new(Outstanding::default()));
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
                outstanding: Arc::clone(&outstanding),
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
            move |worker| read_link(worker, &shared, id, &link, &say, &outstanding),
        )
    };
    if reader.is_err() {
        // The writer ends once its sender is gone, and closes the link.
        lock(&shared.links).open.remove(&id);
    }
}

/// **A connection's writer**: each frame the window hands it, whole, in order; on a write that
/// fails — the frame refused as too long excepted — the link carries nothing more. Told to end, or
/// left with no sender, it ends, closing the link from this worker, so the reader hears the end.
fn write_link(worker: &WorkerCtx, link: &ToolLink, said: &mpsc::Receiver<Say>) {
    while let Ok(Say::Frame(frame)) = said.recv() {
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
    say: &mpsc::Sender<Say>,
    outstanding: &Arc<Mutex<Outstanding>>,
) {
    let mut greeted = false;
    while let Ok(heard) = link.receive(worker) {
        let frame = match heard {
            ToolHeard::Frame(frame) => frame,
            ToolHeard::TooLong { kind, request } => {
                if greeted && kind == ToolFrameKind::Call {
                    let _ = say.send(Say::Frame(ToolFrame::new(
                        ToolFrameKind::Answered,
                        request,
                        EndpointRefusal::FrameTooLong.body(),
                    )));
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
                    let _ = say.send(Say::Frame(ToolFrame::new(
                        ToolFrameKind::Listed,
                        frame.request,
                        EndpointRefusal::Busy.body(),
                    )));
                }
            }
            (true, ToolFrameKind::Call) => {
                carry_call(shared, id, frame.request, &frame.body, say, outstanding);
            }
            // Carried once, and only for a request outstanding — one whose answer is not yet
            // given, its line's reservation still pending included; a cancel of anything else
            // has nothing to cancel and is let go.
            // Kept in the call's own slot, not queued: the window takes it with the inbox
            // (`ToolEndpoint::take`), and a call let go first takes it away.
            (true, ToolFrameKind::Cancel) => {
                if lock(outstanding).cancel(frame.request) {
                    (shared.wake)();
                }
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
    say: &mpsc::Sender<Say>,
    outstanding: &Arc<Mutex<Outstanding>>,
) {
    let refuse = |refusal: EndpointRefusal| {
        let _ = say.send(Say::Frame(ToolFrame::new(
            ToolFrameKind::Answered,
            request,
            refusal.body(),
        )));
    };
    let Some((tool, arguments)) = call_of(body) else {
        refuse(EndpointRefusal::UnreadableCall);
        return;
    };
    let Some(instance) = lock(outstanding).carry(request) else {
        // Past the bound — or a request id this connection already has outstanding, which is no
        // second call to carry.
        refuse(EndpointRefusal::TooManyInFlight);
        return;
    };
    let pending = Arc::new(Mutex::new(Some(PendingCall {
        link,
        request,
        instance,
        tool,
        arguments,
        say: say.clone(),
        outstanding: Arc::clone(outstanding),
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
    instance: u64,
    tool: String,
    arguments: WireValue,
    say: mpsc::Sender<Say>,
    outstanding: Arc<Mutex<Outstanding>>,
}

impl PendingCall {
    /// Parked for the window with the log's answer — or, with no room in the inbox, refused
    /// *busy* **after its reservation came back**: its slot let go (writing nothing), nothing run,
    /// and the request outstanding no more. **Nothing more is parked for it** (Codex's part-2 r2
    /// review, P2-7): a cancel the window kept for this instance finds it outstanding no more and
    /// is let go there ([`ToolEndpoint::is_outstanding`]), so a full inbox is never grown by its
    /// own refusals.
    fn park(self, shared: &Arc<Shared>, reservation: Result<LogSlot, LogUnavailable>) {
        let Self {
            link,
            request,
            instance,
            tool,
            arguments,
            say,
            outstanding,
        } = self;
        let call = ToolInbound::Call {
            link,
            request,
            instance,
            tool,
            arguments,
            reservation,
        };
        if !park_bounded(shared, call) {
            lock(&outstanding).let_go(request, instance);
            let _ = say.send(Say::Frame(ToolFrame::new(
                ToolFrameKind::Answered,
                request,
                EndpointRefusal::Busy.body(),
            )));
        }
    }
}

/// **Into the inbox whatever its length, and the loop woken** — a connection's control traffic,
/// each owed its handling and each bounded where it is said: one hello and one end per connection
/// ([`MAX_TOOL_CONNECTIONS`]), one cancel per outstanding call ([`MAX_CALLS_IN_FLIGHT`]).
/// **The answer owed to one [`ToolEndpoint::resolve_roots`]**: given once, by the worker — or by
/// its drop, every root unresolved, when the worker never ran or ended first.
struct RootsAnswer {
    shared: Arc<Shared>,
    ticket: u64,
    spelled: Vec<String>,
    answered: bool,
    /// Its place in the resolver lane, given back when the answer goes — after it is parked.
    _place: Option<LanePlace>,
}

/// **A place in the resolver lane** ([`MAX_RESOLVERS`]), held by one worker's answer from before
/// its thread starts until the answer is dropped.
struct LanePlace(Arc<Shared>);

impl LanePlace {
    /// A place, or `None` when every place is taken.
    fn take(shared: &Arc<Shared>) -> Option<Self> {
        shared
            .resolving
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |running| {
                (running < MAX_RESOLVERS).then_some(running + 1)
            })
            .ok()
            .map(|_| Self(Arc::clone(shared)))
    }
}

impl Drop for LanePlace {
    fn drop(&mut self) {
        self.0.resolving.fetch_sub(1, Ordering::SeqCst);
    }
}

impl RootsAnswer {
    /// The worker's one step: every root asked of the file system, then the answer parked.
    fn resolve(mut self, worker: &WorkerCtx) {
        let resolver = self.shared.resolver.clone();
        let roots = self
            .spelled
            .iter()
            .map(|spelled| {
                let root = match &resolver {
                    Some(resolver) => resolver(worker, spelled),
                    None => resolve_root(worker, spelled),
                };
                (spelled.clone(), root)
            })
            .collect();
        self.park(roots);
    }

    fn park(&mut self, roots: Vec<(String, Option<ConfigRoot>)>) {
        if self.answered {
            return;
        }
        self.answered = true;
        park(
            &self.shared,
            ToolInbound::RootsResolved {
                ticket: self.ticket,
                roots,
            },
        );
    }
}

impl Drop for RootsAnswer {
    fn drop(&mut self) {
        let unresolved = self
            .spelled
            .iter()
            .map(|spelled| (spelled.clone(), None))
            .collect();
        self.park(unresolved);
    }
}

/// **The answer owed to one [`ToolEndpoint::resolve_page`]**: given once, by the worker — or by
/// its drop, an error, when the worker never ran or ended first.
struct PageAnswer {
    shared: Arc<Shared>,
    ticket: u64,
    answered: bool,
    /// Whether its worker ran: an answer whose worker never started is owed by nobody.
    ran: bool,
    /// Its place in the resolver lane, given back when the answer goes — after it is parked.
    _place: LanePlace,
}

/// **A page's place in the resolver lane**, held from before its pane is made until its worker's
/// answer goes ([`ToolEndpoint::page_place`]); dropped unused, it is given back.
pub(crate) struct PagePlace(LanePlace);

impl PageAnswer {
    fn park(&mut self, canonical: std::io::Result<PathBuf>) {
        if self.answered {
            return;
        }
        self.answered = true;
        park(
            &self.shared,
            ToolInbound::PageResolved {
                ticket: self.ticket,
                canonical,
            },
        );
    }
}

impl Drop for PageAnswer {
    fn drop(&mut self) {
        // A worker that ran and ended unanswered: unread, by the kind the preview's card already
        // says (`PreviewFault::Unreadable`). One that never started has said so to its caller.
        if self.ran {
            self.park(Err(std::io::Error::from(std::io::ErrorKind::TimedOut)));
        }
    }
}

#[cfg(test)]
thread_local! {
    /// [`ToolEndpoint::fail_the_next_page_worker`]'s switch.
    static FAIL_NEXT_PAGE_WORKER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// **The final path of an agent's page's file, asked of the file system.**
fn resolve_page(_worker: &WorkerCtx, path: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(path)
}

/// **The root `spelled` resolves to, asked of the file system** — the folder's final path when it
/// is a folder that opens; `None` otherwise.
fn resolve_root(_worker: &WorkerCtx, spelled: &str) -> Option<ConfigRoot> {
    let root = bt_platform::config_root::resolve_config_root(Path::new(spelled), |folder| {
        let real = std::fs::canonicalize(folder).ok()?;
        std::fs::metadata(&real)
            .is_ok_and(|meta| meta.is_dir())
            .then_some(real)
    })?;
    ConfigRoot::resolved(&root)
}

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
pub(crate) fn listing_body(listing: &[PublishedTool]) -> Vec<u8> {
    let tools = listing
        .iter()
        .map(|tool| {
            let mut item = Map::new();
            item.insert("name".to_owned(), Value::String(tool.name.clone()));
            item.insert(
                "description".to_owned(),
                Value::String(tool.description.clone()),
            );
            item.insert(
                "inputSchema".to_owned(),
                serde_json::from_str(&tool.input_schema).unwrap_or(Value::Null),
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

#[cfg(test)]
mod outstanding_tests {
    use super::Outstanding;

    /// RED (Codex's part-2 r2 review, P2-7) — **a cancel belongs to the call it was carried for**:
    /// request 7 is carried and cancelled, then let go (refused *busy*); the id is reused by a new
    /// call. The old cancel's instance is outstanding no more, the new call's is, and letting the
    /// old instance go again leaves the new call outstanding.
    ///
    /// MUTATION: answer `is` by the request id alone — the old cancel is taken for the new call.
    #[test]
    fn a_cancel_of_a_call_let_go_never_reaches_the_call_that_reuses_its_id() {
        let mut outstanding = Outstanding::default();
        let first = outstanding.carry(7).expect("carried");
        assert!(outstanding.cancel(7));
        assert!(!outstanding.cancel(7), "a cancel is carried once");
        outstanding.let_go(7, first);
        assert!(
            outstanding.take_cancels().is_empty(),
            "the cancel went with its call"
        );
        let second = outstanding.carry(7).expect("the id is free again");
        assert_ne!(first, second);
        assert!(!outstanding.is(7, first), "the old cancel finds nothing");
        assert!(outstanding.is(7, second));
        outstanding.let_go(7, first);
        assert!(
            outstanding.is(7, second),
            "the old instance lets go of nothing"
        );
        assert_eq!(outstanding.carry(7), None, "no second call under one id");
    }

    /// RED (Codex's part-2 r3 review, P2-7) — **a kept cancel is the call's one slot**: cancels of
    /// calls let go before the window took them leave nothing behind, however many rounds; a
    /// cancel the window takes names the instance it was carried for.
    ///
    /// MUTATION: keep the untaken cancel past `let_go` — the rounds pile up.
    #[test]
    fn cancels_of_calls_let_go_untaken_never_pile_up() {
        let mut outstanding = Outstanding::default();
        for _ in 0..100 {
            let call = outstanding.carry(7).expect("carried");
            assert!(outstanding.cancel(7));
            outstanding.let_go(7, call);
            assert!(outstanding.untaken.is_empty());
        }
        let call = outstanding.carry(7).expect("carried");
        assert!(outstanding.cancel(7));
        assert_eq!(outstanding.take_cancels(), [(7, call)]);
        assert!(outstanding.take_cancels().is_empty(), "taken once");
    }
}
