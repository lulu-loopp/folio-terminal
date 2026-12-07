//! **The tool face on the window thread: every frame the endpoint carried, answered** (MC1; 0.5.0
//! T-05-MCP-PANE-TOOLS; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §2–§5).
//!
//! The endpoint's threads ([`crate::tool_wire`]) park what they hear and wake the loop
//! (`AppEvent::ToolSpoke`); here, on the window thread where the session registry and the face
//! live, each is answered ([`FolioApp::serve_tool_endpoint`]):
//!
//! - `hello` → `ToolFace::initialize`: the connection's `ConnectionId` and the verifier of its
//!   credential kept against the link — never the raw value — and `welcome`, or `refused` with the
//!   face's word and the link let go;
//! - `list` → the face's listing;
//! - `call` → `ToolFace::arrive` with the line the reader reserved before it parked the call, then
//!   `ToolFace::admit` with the product's host ([`crate::tool_host::ProductHost`]); a call answered
//!   later — a card raised — is kept by its operation id against its link and request id;
//! - **the configuration-root hop** (the note's §5, *the canonical root*): a run's call that will
//!   meet the grant door (`ToolFace::meets_door`) is **held between its arrival and its
//!   admission** while a worker resolves its run's configuration root
//!   (`tool_wire::ToolEndpoint::resolve_roots`) — the window never asks the file system — and is
//!   admitted when the answer comes back (`ToolInbound::RootsResolved`), the door comparing the
//!   canonical root; a root that does not resolve refuses it `root_moved`. A grant card's answer
//!   is held the same way before it is applied: its own caller's root and those of every call
//!   still waiting on a card it may cover are resolved again. A cancel or a link's end during the
//!   hop withdraws the call before its admission, `not_executed`. A call that meets no door, or a
//!   run that named no root, takes no hop;
//! - `cancel` → `ToolFace::cancel` (`outcome_unknown:withdrawn` once admitted); a cancel that
//!   arrives before its call (the call still at the log's writer) is kept, and the call is then
//!   withdrawn before its admission, `not_executed`;
//! - the link's end → `ToolFace::connection_closed` (each call waiting on it ended, its card
//!   withdrawn), the connection taken out of the registry.
//!
//! Each turn ([`FolioApp::serve_tools_turn`]) carries the answers that came later to the calls that
//! wait for them: the person's answers to grant cards, the agent's questions answered or gone (its
//! session ended, its child replaced, its run or its connection gone), the grants `grants.json` took
//! away (a revoke ends what they admitted).

use std::collections::{HashMap, HashSet};

use bt_platform::tool_frame::{ToolFrame, ToolFrameKind};
use bt_workbench::grant::ConfigRoot;
use bt_workbench::session::{ConnectionId, ConnectionStanding, ToolVerifier};
use bt_workbench::tool_face::grant_door::GrantAnswer;
use bt_workbench::tool_face::source_envelope::{ServerAnswer, ToolReply};
use bt_workbench::tool_face::{
    CallArrival, CallProgress, CancelCause, OperationId, ToolCaller, ToolFace, ToolPrincipal,
    ToolRequest,
};

use bt_workbench::grant::GrantKey;

use crate::grant_records::{EndsAccess, RevokeAtFace};
use crate::tool_host::{BrowserOrder, PageOrder, ProductHost};
use crate::tool_wire::{LinkId, ToolEndpoint, ToolInbound, listing_body, reply_body};
use crate::window_seam::Backend;
use crate::{FolioApp, SessionRegistry};

/// **What a hosted call that reached no server is answered** — no server is configured before
/// ticket 28, so none can be dispatched.
const NOT_HOSTED: &str = "No server is configured for this tool.";

/// **The grants `grants.json` took away since the last turn**, gathered off the store before the
/// face's host borrows it.
#[derive(Default)]
struct WithdrawnGrants(Vec<GrantKey>);

impl EndsAccess for WithdrawnGrants {
    fn revoked_access(&mut self, key: &GrantKey) {
        self.0.push(key.clone());
    }
}

/// A connection the face made: its id, and the verifier its calls present.
#[derive(Clone, Copy, Debug)]
struct Connected {
    connection: ConnectionId,
    credential: ToolVerifier,
}

/// **What waits for its configuration roots** (the root hop), by the ticket its worker answers.
#[derive(Debug)]
enum Held {
    /// A call between its arrival and its admission, with the link and request id it came on.
    Arrival {
        arrival: CallArrival,
        link: LinkId,
        request: u64,
    },
    /// A grant card's answer, not yet applied.
    Answer {
        operation: OperationId,
        answer: GrantAnswer,
    },
}

/// **The face and what the window keeps for the calls on its connections**, on the application.
#[derive(Debug, Default)]
pub(crate) struct ToolDesk {
    pub(crate) face: ToolFace,
    /// The endpoint, once opened (its writer's; a test's own).
    pub(crate) endpoint: Option<ToolEndpoint>,
    connections: HashMap<LinkId, Connected>,
    /// Calls answered later, by operation: the link and the request id they came on.
    calls: HashMap<OperationId, (LinkId, u64)>,
    requests: HashMap<(LinkId, u64), OperationId>,
    /// Cancels heard before their call reached the window.
    cancelled_early: HashSet<(LinkId, u64, u64)>,
    /// Calls and grant answers waiting for their configuration roots, by ticket.
    held: HashMap<u64, Held>,
    last_ticket: u64,
    /// Agents' pages whose file a worker is asking the disk for, by ticket: each open's answer
    /// waits for its page to land (`FolioApp::agents_page_resolved`).
    pub(crate) pages: HashMap<u64, PendingPage>,
    /// **Agents' approved panes whose shell is being born**, by session (Codex's part-2 r3
    /// review, P1): each open is answered when its shell lands (`Runtime::land_births`) — its
    /// pane, or why it was refused — or when its pane goes first (`FolioApp::settle_agent_births`).
    pub(crate) births: HashMap<bt_workbench::session::SessionId, PendingBirth>,
}

/// **An agent's approved pane open waiting for its shell**: the open, and the tab it stands in.
#[derive(Debug)]
pub(crate) struct PendingBirth {
    pub(crate) operation: OperationId,
    pub(crate) tab: bt_workbench::tool_face::TabRef,
}

/// **An agent's page open waiting for its file's final path**: the open, the seat it made and
/// that seat's preview id, the window and tab it stands in, and the file as named.
#[derive(Debug)]
pub(crate) struct PendingPage {
    pub(crate) operation: OperationId,
    pub(crate) window: winit::window::WindowId,
    pub(crate) leaf: crate::LeafId,
    pub(crate) preview: bt_workbench::session::PreviewPaneId,
    pub(crate) tab: bt_workbench::tool_face::TabRef,
    pub(crate) path: std::path::PathBuf,
}

impl ToolDesk {
    /// **A place in the resolver lane for an agent's page**, before its pane is made; `None`
    /// when the lane is full (or no endpoint is served).
    pub(crate) fn page_place(&self) -> Option<crate::tool_wire::PagePlace> {
        self.endpoint.as_ref()?.page_place()
    }

    /// **An agent's page asked of the disk**: kept under a fresh ticket and its file handed to
    /// the endpoint's resolver lane in the place `place` holds. Answers whether it was asked (an
    /// endpoint is open).
    pub(crate) fn ask_for_page(
        &mut self,
        page: PendingPage,
        place: crate::tool_wire::PagePlace,
    ) -> std::io::Result<()> {
        let Some(endpoint) = &self.endpoint else {
            return Err(std::io::Error::other("the tool endpoint is closed"));
        };
        self.last_ticket += 1;
        let ticket = self.last_ticket;
        endpoint.resolve_page(ticket, page.path.clone(), place)?;
        self.pages.insert(ticket, page);
        Ok(())
    }

    /// **Answer request `request` of `link` with `reply`.**
    fn answer(&self, link: LinkId, request: u64, reply: &ToolReply) {
        if let Some(endpoint) = &self.endpoint {
            endpoint.say(
                link,
                ToolFrame::new(ToolFrameKind::Answered, request, reply_body(reply)),
            );
            endpoint.call_settled(link, request);
        }
    }

    /// **Where operation `operation` stands now**: answered (its call let go), or still waiting.
    fn progress(&mut self, operation: OperationId, progress: CallProgress) {
        match progress {
            CallProgress::Replied(reply) => {
                if let Some((link, request)) = self.calls.remove(&operation) {
                    self.requests.remove(&(link, request));
                    self.answer(link, request, &reply);
                }
            }
            CallProgress::Waiting(_) => {}
        }
    }

    /// **A call answered later**, by its operation id.
    fn answered_later(&mut self, operation: OperationId, reply: ToolReply) {
        self.progress(operation, CallProgress::Replied(reply));
    }

    /// **Request `request` of `link` after its admission**: answered, or kept by its operation id
    /// while it waits.
    fn admitted(&mut self, link: LinkId, request: u64, progress: CallProgress) {
        match progress {
            CallProgress::Replied(reply) => self.answer(link, request, &reply),
            CallProgress::Waiting(operation) => {
                self.calls.insert(operation, (link, request));
                self.requests.insert((link, request), operation);
            }
        }
    }

    /// **Hold `held` while a worker resolves the roots `spelled`** (the root hop).
    fn hold(&mut self, held: Held, spelled: Vec<String>) {
        self.last_ticket += 1;
        let ticket = self.last_ticket;
        self.held.insert(ticket, held);
        if let Some(endpoint) = &self.endpoint {
            endpoint.resolve_roots(ticket, spelled);
        }
    }

    /// **The call held for its roots that came as request `request` of `link`**, taken out.
    fn take_held_arrival(&mut self, link: LinkId, request: u64) -> Option<CallArrival> {
        let ticket = self.held.iter().find_map(|(ticket, held)| match held {
            Held::Arrival {
                link: on,
                request: asked,
                ..
            } if *on == link && *asked == request => Some(*ticket),
            _ => None,
        })?;
        match self.held.remove(&ticket)? {
            Held::Arrival { arrival, .. } => Some(arrival),
            Held::Answer { .. } => None,
        }
    }
}

/// **Whether `caller` still stands**: its session live, and its connection still bound as the
/// call was — its run the same, or a program in the pane.
pub(crate) fn caller_stands(registry: &SessionRegistry, caller: &ToolCaller) -> bool {
    registry.is_live(caller.session)
        && match (caller.principal, registry.connection(caller.connection)) {
            (ToolPrincipal::Run(asked), ConnectionStanding::Run(now)) => asked == now,
            (
                ToolPrincipal::ProgramInPane,
                ConnectionStanding::Run(_) | ConnectionStanding::ProgramInPane,
            ) => true,
            _ => false,
        }
}

impl<B: Backend> crate::App<B> {
    /// **Publish the hosted servers' tools** (MCN §3; the face's `publish_hosted`) and tell every
    /// welcomed connection that the list changed (`notifications/tools/list_changed`): its next
    /// `tools/list` answers the new list. Answers the tools not exported, and why.
    #[allow(
        dead_code,
        reason = "T-05-HOSTED-SERVERS until 2027-03-31: the hosting (0.5.0 plan ticket 28) publishes its servers' tools through this"
    )]
    pub(crate) fn publish_hosted_tools(
        &mut self,
        tools: &[bt_workbench::tool_face::HostedTool],
    ) -> Vec<bt_workbench::tool_face::Unexported> {
        let unexported = self.tool_desk.face.publish_hosted(tools);
        if let Some(endpoint) = &self.tool_desk.endpoint {
            for link in self.tool_desk.connections.keys() {
                endpoint.say(*link, ToolFrame::new(ToolFrameKind::Changed, 0, Vec::new()));
            }
        }
        unexported
    }

    /// **The tool endpoint the claim-gated door opened**, if it opened one: its frames are this
    /// application's to answer.
    pub(crate) fn adopt_tool_endpoint(&mut self, endpoint: Option<ToolEndpoint>) {
        self.tool_desk.endpoint = endpoint;
    }

    /// **The process is going: every agent's question still waiting is gone** — each `card_ask`
    /// answered `gone` once, through the tool face, before the endpoint's writers go with the
    /// process.
    pub(crate) fn end_every_tool_question(&mut self) {
        self.question_desk.end_every_question();
        for (operation, answer) in self.question_desk.take_answers() {
            if let Some(reply) = self.tool_desk.face.card_answered(operation, answer) {
                self.tool_desk.answered_later(operation, reply);
            }
        }
    }
}

impl<B: Backend> FolioApp<B> {
    /// **`body` with the face, the registry and the product's host for this turn.**
    fn with_tool_face<R>(
        &mut self,
        body: impl FnOnce(&mut ToolDesk, &SessionRegistry, &mut ProductHost<'_, B>) -> R,
    ) -> Option<R> {
        let windows = &self.windows;
        let platform = self.platform;
        let app = self.app.as_mut()?;
        let mut host = ProductHost {
            windows,
            registry: &app.session_registry,
            grant_desk: &mut app.grant_desk,
            grant_store: &mut app.grant_store,
            settings: app.settings_store.loaded(),
            questions: &mut app.question_desk,
            roads: &mut app.host_roads,
            platform,
            folders: &app.profile_folders,
            programs: &app.profile_programs,
            roots_now: HashMap::new(),
        };
        let answered = body(&mut app.tool_desk, &app.session_registry, &mut host);
        self.carry_browser_orders();
        self.carry_pane_orders();
        self.carry_page_orders();
        Some(answered)
    }

    /// **What the page tools asked during the face's call, carried out** (0.5.0
    /// T-05-BROWSER-TOOLS) — in the order the face asked them: each call's checks of the moment,
    /// then its page asked; a refusal there is its answer, handed to the face on the next turn. A
    /// withdrawal of a call still waiting here takes it back unasked.
    fn carry_page_orders(&mut self) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let mut orders = std::mem::take(&mut app.host_roads.page_orders);
        let withdrawn: Vec<OperationId> = orders
            .iter()
            .filter_map(|order| match order {
                PageOrder::Withdraw(operation) => Some(*operation),
                PageOrder::Ask { .. } => None,
            })
            .collect();
        orders.retain(|order| {
            !matches!(order, PageOrder::Ask { operation, .. } if withdrawn.contains(operation))
        });
        for order in orders {
            match order {
                PageOrder::Ask {
                    caller,
                    operation,
                    pane,
                    call,
                } => {
                    if let Err(refused) =
                        self.ask_agent_browser_page(&caller, operation, pane, call)
                        && let Some(app) = self.app.as_mut()
                    {
                        app.page_tools.refuse(operation, refused);
                    }
                }
                PageOrder::Withdraw(operation) => self.withdraw_agent_browser_page(operation),
            }
        }
    }

    /// **What the browser verbs admitted during the face's call, carried out** — opens, withdrawn
    /// opens and closes, in the order the face asked them. A withdrawal of an open still waiting
    /// here takes the open back unopened: nobody is told of a pane that was never made.
    fn carry_browser_orders(&mut self) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        let mut orders = std::mem::take(&mut app.host_roads.browser_orders);
        let withdrawn: Vec<OperationId> = orders
            .iter()
            .filter_map(|order| match order {
                BrowserOrder::Withdraw(operation) => Some(*operation),
                _ => None,
            })
            .collect();
        orders.retain(|order| {
            !matches!(order, BrowserOrder::Open(operation, _) if withdrawn.contains(operation))
        });
        for order in orders {
            match order {
                BrowserOrder::Open(operation, prepared) => {
                    self.open_prepared_agent_browser(operation, prepared);
                }
                BrowserOrder::Withdraw(operation) => self.withdraw_agent_browser_open(operation),
                BrowserOrder::Close(pane) => self.close_browser_pane(pane),
            }
        }
    }

    /// **Everything the tool endpoint heard since the last look, answered** (`AppEvent::ToolSpoke`).
    pub(crate) fn serve_tool_endpoint(&mut self) {
        let Some(endpoint) = self
            .app
            .as_ref()
            .and_then(|app| app.tool_desk.endpoint.clone())
        else {
            return;
        };
        for inbound in endpoint.take() {
            match inbound {
                ToolInbound::Hello { link, credential } => self.hello(&endpoint, link, credential),
                ToolInbound::List { link, request } => {
                    let listed = self.app.as_ref().and_then(|app| {
                        app.tool_desk
                            .connections
                            .contains_key(&link)
                            .then(|| listing_body(&app.tool_desk.face.published_listing()))
                    });
                    if let Some(listed) = listed {
                        endpoint.say(link, ToolFrame::new(ToolFrameKind::Listed, request, listed));
                    }
                }
                ToolInbound::Call {
                    link,
                    request,
                    instance,
                    tool,
                    arguments,
                    reservation,
                } => {
                    self.with_tool_face(|desk, registry, host| {
                        let Some(connected) = desk.connections.get(&link).copied() else {
                            // Its hello was refused and the link let go: the slot goes with the
                            // call, writing nothing, and nobody is there to answer.
                            return;
                        };
                        let call = ToolRequest {
                            connection: connected.connection,
                            credential: connected.credential,
                            tool: &tool,
                            arguments: &arguments,
                        };
                        if desk.cancelled_early.remove(&(link, request, instance)) {
                            let reply = match reservation {
                                Err(_) => desk.face.call(registry, host, call, reservation),
                                Ok(slot) => {
                                    let reply = match desk.face.arrive(registry, host, call, slot) {
                                        Ok(arrival) => desk.face.withdraw_before_admission(arrival),
                                        Err(reply) => reply,
                                    };
                                    CallProgress::Replied(reply)
                                }
                            };
                            if let CallProgress::Replied(reply) = reply {
                                desk.answer(link, request, &reply);
                            }
                            return;
                        }
                        let slot = match reservation {
                            Ok(slot) => slot,
                            Err(unavailable) => {
                                let refused =
                                    desk.face.call(registry, host, call, Err(unavailable));
                                desk.admitted(link, request, refused);
                                return;
                            }
                        };
                        let arrival = match desk.face.arrive(registry, host, call, slot) {
                            Ok(arrival) => arrival,
                            Err(reply) => return desk.answer(link, request, &reply),
                        };
                        // The root hop: a call the door will decide waits here for its run's root.
                        let spelled = if desk.face.meets_door(&*host, &arrival) {
                            host.roots_to_resolve([*arrival.caller()])
                        } else {
                            Vec::new()
                        };
                        if spelled.is_empty() {
                            let progress = desk.face.admit(registry, host, arrival);
                            desk.admitted(link, request, progress);
                        } else {
                            desk.hold(
                                Held::Arrival {
                                    arrival,
                                    link,
                                    request,
                                },
                                spelled,
                            );
                        }
                    });
                }
                ToolInbound::Cancel {
                    link,
                    request,
                    instance,
                } => {
                    // A cancel of a call let go — answered, or refused *busy* on the reader's
                    // side — is no cancel of a later call that reuses its id (P2-7).
                    if !endpoint.is_outstanding(link, request, instance) {
                        continue;
                    }
                    self.with_tool_face(|desk, _, host| {
                        // Still waiting for its root: withdrawn before its admission.
                        if let Some(arrival) = desk.take_held_arrival(link, request) {
                            let reply = desk.face.withdraw_before_admission(arrival);
                            desk.answer(link, request, &reply);
                            return;
                        }
                        match desk.requests.get(&(link, request)).copied() {
                            Some(operation) => {
                                if let Some(reply) =
                                    desk.face.cancel(host, operation, CancelCause::Withdrawn)
                                {
                                    desk.answered_later(operation, reply);
                                }
                            }
                            // Outstanding and not here yet: its reservation is still at the log's
                            // writer. Kept, at most one per outstanding call, for its arrival.
                            None => {
                                desk.cancelled_early.insert((link, request, instance));
                            }
                        }
                    });
                }
                ToolInbound::Closed { link } => self.link_closed(&endpoint, link),
                ToolInbound::RootsResolved { ticket, roots } => self.roots_resolved(ticket, roots),
                ToolInbound::PageResolved { ticket, canonical } => {
                    self.agents_page_resolved(ticket, canonical);
                }
            }
        }
        // A cancel kept for a call refused *busy* on the reader's side — outstanding no more, and
        // never told to the window (P2-7) — is let go: the kept cancels stay bounded by the calls
        // outstanding.
        if let Some(app) = self.app.as_mut() {
            app.tool_desk
                .cancelled_early
                .retain(|&(on, asked, carried)| endpoint.is_outstanding(on, asked, carried));
        }
        self.serve_tools_turn();
    }

    /// **A hello**: a connection for the child its credential names, or the face's refusal.
    fn hello(&mut self, endpoint: &ToolEndpoint, link: LinkId, credential: Option<ToolVerifier>) {
        let Some(app) = self.app.as_mut() else {
            return;
        };
        if app.tool_desk.connections.contains_key(&link) {
            return;
        }
        let made =
            match credential {
                Some(credential) => ToolFace::initialize(&mut app.session_registry, credential)
                    .map(|connection| Connected {
                        connection,
                        credential,
                    }),
                None => Err(bt_workbench::tool_face::CallRefusal::UnknownCredential),
            };
        match made {
            Ok(connected) => {
                app.tool_desk.connections.insert(link, connected);
                endpoint.say(link, ToolFrame::new(ToolFrameKind::Welcome, 0, Vec::new()));
            }
            Err(refusal) => {
                endpoint.say(
                    link,
                    ToolFrame::new(
                        ToolFrameKind::Refused,
                        0,
                        refusal.word().as_bytes().to_vec(),
                    ),
                );
                endpoint.hang_up(link);
            }
        }
    }

    /// **A link ended**: every call waiting on its connection ended with it, the connection taken
    /// out of the registry, and the link let go.
    fn link_closed(&mut self, endpoint: &ToolEndpoint, link: LinkId) {
        let connected = self
            .app
            .as_mut()
            .and_then(|app| app.tool_desk.connections.remove(&link));
        if let Some(connected) = connected {
            self.with_tool_face(|desk, _, host| {
                // Nobody is there to tell: each reply goes with the link.
                let _ = desk.face.connection_closed(host, connected.connection);
            });
            if let Some(app) = self.app.as_mut() {
                app.session_registry.disconnect(connected.connection);
            }
        }
        if let Some(app) = self.app.as_mut() {
            let desk = &mut app.tool_desk;
            desk.calls.retain(|_, (on, _)| *on != link);
            desk.requests.retain(|(on, _), _| *on != link);
            desk.cancelled_early.retain(|(on, ..)| *on != link);
            // The calls of the link still waiting for their roots: withdrawn before admission, and
            // nobody to tell.
            let gone: Vec<u64> = desk
                .held
                .iter()
                .filter_map(|(ticket, held)| match held {
                    Held::Arrival { link: on, .. } if *on == link => Some(*ticket),
                    _ => None,
                })
                .collect();
            for ticket in gone {
                if let Some(Held::Arrival { arrival, .. }) = desk.held.remove(&ticket) {
                    let _ = desk.face.withdraw_before_admission(arrival);
                }
            }
        }
        endpoint.forget(link);
    }

    /// **The roots asked under `ticket`, resolved** (the root hop's answer): what was held for
    /// them is handed to the face now, the host answering each caller's root from `roots` — a call
    /// admitted, a grant answer applied. A ticket whose call was withdrawn meanwhile holds nothing.
    fn roots_resolved(&mut self, ticket: u64, roots: Vec<(String, Option<ConfigRoot>)>) {
        let answered = self
            .with_tool_face(|desk, registry, host| {
                let held = desk.held.remove(&ticket)?;
                host.roots_now = roots.into_iter().collect();
                let answered = match held {
                    Held::Arrival {
                        arrival,
                        link,
                        request,
                    } => {
                        let progress = desk.face.admit(registry, host, arrival);
                        desk.admitted(link, request, progress);
                        None
                    }
                    Held::Answer { operation, answer } => {
                        apply_grant_answer(desk, registry, host, operation, answer);
                        Some(operation)
                    }
                };
                host.roots_now.clear();
                answered
            })
            .flatten();
        // A proposal's card answered: its picture has been seen for the last time.
        if let (Some(operation), Some(app)) = (answered, self.app.as_mut()) {
            app.page_tools.forget_picture(operation);
        }
    }

    /// **The answers that came since the last turn, carried to the calls waiting for them**: grant
    /// cards answered, questions answered or gone, grants `grants.json` took away, hosted calls no
    /// server took.
    pub(crate) fn serve_tools_turn(&mut self) {
        let mut withdrawn = WithdrawnGrants::default();
        // Each agent's browser answered — after its withdrawal has taken back what it withdrew
        // (ticket 20), so a withdrawn open is answered by nobody.
        let mut opened = Vec::new();
        // And each page tool's answer, and every agent's browser pane gone since (0.5.0
        // T-05-BROWSER-TOOLS): the grant door lets go of what held for a pane before a page answer
        // is weighed.
        let mut paged = Vec::new();
        let mut closed = Vec::new();
        // A `Ready` queued since the last turn whose pane closed, lost its connection or changed
        // hands meanwhile is answered so first (Codex's part-2 review, P2-10); letting such a pane
        // go is the turn's settle's.
        let _ = self.settle_agent_browser_answers();
        // An approved pane that went before its shell landed is answered so (r3, P1).
        self.settle_agent_births();
        if let Some(app) = self.app.as_mut() {
            app.take_withdrawn_grants(&mut withdrawn);
            opened = app.agent_browsers.take_answers();
            paged = app.page_tools.take_answers();
            closed = app.page_tools.take_closed_panes();
        }
        let mut cards_answered = Vec::new();
        self.with_tool_face(|desk, registry, host| {
            for (operation, answer) in opened {
                if let Some(reply) = desk.face.browser_opened(operation, answer) {
                    desk.answered_later(operation, reply);
                }
            }
            for (operation, opened) in std::mem::take(&mut host.roads.pane_answers) {
                if let Some(reply) = desk.face.pane_opened(operation, opened) {
                    desk.answered_later(operation, reply);
                }
            }
            for (operation, focused) in std::mem::take(&mut host.roads.focus_answers) {
                if let Some(reply) = desk.face.pane_focused(operation, focused) {
                    desk.answered_later(operation, reply);
                }
            }
            for pane in closed {
                desk.face.browser_pane_closed(pane);
            }
            for (operation, answer) in paged {
                if let Some(progress) = desk
                    .face
                    .browser_answered(registry, host, operation, answer)
                {
                    desk.progress(operation, progress);
                }
            }
            let answers = std::mem::take(&mut *host.roads.grant_answers.borrow_mut());
            for (operation, answer) in answers {
                host.roads.grant_asks.remove(&operation);
                cards_answered.push(operation);
                // The root hop before an answer is applied: its caller's root, and the roots of
                // the calls it may admit with it, resolved again.
                let spelled = host.roots_to_resolve(desk.face.grant_waiters());
                if spelled.is_empty() {
                    apply_grant_answer(desk, registry, host, operation, answer);
                } else {
                    desk.hold(Held::Answer { operation, answer }, spelled);
                }
            }
            host.questions
                .settle_gone(|caller| caller_stands(registry, caller));
            for (operation, answer) in host.questions.take_answers() {
                if let Some(reply) = desk.face.card_answered(operation, answer) {
                    desk.answered_later(operation, reply);
                }
            }
            let mut revoke = RevokeAtFace {
                face: &mut desk.face,
                host,
                ended: Vec::new(),
            };
            for key in &withdrawn.0 {
                revoke.revoked_access(key);
            }
            let ended = std::mem::take(&mut revoke.ended);
            for (operation, reply) in ended {
                desk.answered_later(operation, reply);
            }
            for operation in std::mem::take(&mut host.roads.undispatched) {
                let answer = ServerAnswer::RpcError {
                    code: -32_601,
                    message: NOT_HOSTED.to_owned(),
                };
                if let Some(reply) = desk.face.hosted_answered(operation, &answer) {
                    desk.answered_later(operation, reply);
                }
            }
        });
        // A proposal's card answered: its picture has been seen for the last time.
        if let Some(app) = self.app.as_mut() {
            for operation in cards_answered {
                app.page_tools.forget_picture(operation);
            }
        }
    }
}

/// **A grant card's answer applied** (`ToolFace::grant_answered`): its call answered or run, and
/// every call it admitted with it.
fn apply_grant_answer<B: Backend>(
    desk: &mut ToolDesk,
    registry: &SessionRegistry,
    host: &mut ProductHost<'_, B>,
    operation: OperationId,
    answer: GrantAnswer,
) {
    if let Some(answered) = desk.face.grant_answered(registry, host, operation, answer) {
        desk.progress(operation, answered.answered);
        for (resumed, progress) in answered.resumed {
            desk.progress(resumed, progress);
        }
    }
}

#[cfg(test)]
#[path = "tool_desk_tests.rs"]
mod tool_desk_tests;
