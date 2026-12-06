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
//! - `call` → `ToolFace::call` with the line the reader reserved before it parked the call, and the
//!   product's host ([`crate::tool_host::ProductHost`]); a call answered later — a card raised —
//!   is kept by its operation id against its link and request id;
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
use bt_workbench::session::{ConnectionId, ConnectionStanding, ToolVerifier};
use bt_workbench::tool_face::source_envelope::{ServerAnswer, ToolReply};
use bt_workbench::tool_face::{
    CallProgress, CancelCause, OperationId, ToolCaller, ToolFace, ToolPrincipal, ToolRequest,
};

use bt_workbench::grant::GrantKey;

use crate::grant_records::{EndsAccess, RevokeAtFace};
use crate::tool_host::{BrowserOrder, ProductHost};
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
    cancelled_early: HashSet<(LinkId, u64)>,
}

impl ToolDesk {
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
            grant_store: &app.grant_store,
            settings: app.settings_store.loaded(),
            questions: &mut app.question_desk,
            roads: &mut app.host_roads,
            platform,
            folders: &app.profile_folders,
            root_now: None,
        };
        let answered = body(&mut app.tool_desk, &app.session_registry, &mut host);
        self.carry_browser_orders();
        self.carry_pane_orders();
        Some(answered)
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
                        if desk.cancelled_early.remove(&(link, request)) {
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
                        match desk.face.call(registry, host, call, reservation) {
                            CallProgress::Replied(reply) => desk.answer(link, request, &reply),
                            CallProgress::Waiting(operation) => {
                                desk.calls.insert(operation, (link, request));
                                desk.requests.insert((link, request), operation);
                            }
                        }
                    });
                }
                ToolInbound::Cancel { link, request } => {
                    self.with_tool_face(|desk, _, host| {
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
                            None if endpoint.is_outstanding(link, request) => {
                                desk.cancelled_early.insert((link, request));
                            }
                            None => {}
                        }
                    });
                }
                ToolInbound::Closed { link } => self.link_closed(&endpoint, link),
            }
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
            desk.cancelled_early.retain(|(on, _)| *on != link);
        }
        endpoint.forget(link);
    }

    /// **The answers that came since the last turn, carried to the calls waiting for them**: grant
    /// cards answered, questions answered or gone, grants `grants.json` took away, hosted calls no
    /// server took.
    pub(crate) fn serve_tools_turn(&mut self) {
        let mut withdrawn = WithdrawnGrants::default();
        // Each agent's browser answered — after its withdrawal has taken back what it withdrew
        // (ticket 20), so a withdrawn open is answered by nobody.
        let mut opened = Vec::new();
        if let Some(app) = self.app.as_mut() {
            app.take_withdrawn_grants(&mut withdrawn);
            opened = app.agent_browsers.take_answers();
        }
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
            let answers = std::mem::take(&mut *host.roads.grant_answers.borrow_mut());
            for (operation, answer) in answers {
                host.roads.grant_asks.remove(&operation);
                if let Some(answered) = desk.face.grant_answered(registry, host, operation, answer)
                {
                    desk.progress(operation, answered.answered);
                    for (resumed, progress) in answered.resumed {
                        desk.progress(resumed, progress);
                    }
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
    }
}

#[cfg(test)]
#[path = "tool_desk_tests.rs"]
mod tool_desk_tests;
