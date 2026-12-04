//! **The attention domain: the ledger that decides whether a pane is asking, and nothing that
//! draws, carries or delivers that answer** (`docs/ARCHITECTURE.md` §12.1, D-57) — **and the
//! session registry beside it** ([`session`]: which session a pane is, which child of it is
//! running, and the credentials each child was given; C1, `docs/plans/design/session-identity-2026-12-03.md`),
//! **and the grant door's asks and answers** ([`grant`]: the card's frozen question, its queue and
//! its one-use answers; V6a and C5, `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §5),
//! **and the tool face** ([`tool_face`]: the verbs an agent calls, who is calling, the one
//! effect-admission point, the untrusted-result envelope and the action log's line; T1, T2, C6,
//! the same note §2–§4).
//!
//! This is where a caller stops (`docs/ARCHITECTURE.md` §1). Everything here is a pure function of
//! what is handed in; nothing reads a window, a clock, a file or the environment.
//!
//! | into the domain | out of the domain |
//! |---|---|
//! | a normalized producer event ([`attention::Event`]) | trace lines, one per decision ([`attention::Outcome::lines`]) |
//! | the child it is about, a session and its incarnation ([`attention::Site`]) | the one interruption an episode may spend ([`attention::Raised`]) |
//! | how far a notification can reach ([`attention::Reach`]) | the state and grounds of a pane's account |
//! | the supplied time (an [`std::time::Instant`], never read here) | the next deadline a child owes ([`attention::ChildAttention::next_expiry`]) |
//! | the window's place allocator ([`attention::Places`]) | a place in the window's queue |
//! | the notification switches ([`attention::NotificationSwitches`]) | |
//!
//! **The ledger's invariants** (`docs/RULES.md` row 29): an episode is one unanswered request from
//! one pane, and only [`attention::AttentionLedger`] may mint one; each credential carries a
//! strictly increasing generation and each answer a watermark, so a generation above the watermark
//! is unanswered and one at or below it has been dealt with; seeing is not answering; announced
//! signals mint nothing and take no place; a desktop interruption is spent at most once per episode.
//! Places in the window's queue are issued only by the ledger ([`attention::Places`]).
//!
//! **What stays out.** Ingress (the endpoint, the verb, capability minting), the per-agent mapping
//! tables, the hook installers, the reach rule, and the routing of an arrival to a pane by walking
//! the window's tabs all live in `bt-app` (`docs/plans/design/ownership-census-2026-09-25.md` §5.2
//! and revision (b) §R6). `Instant` is an in-process input here and is never serialized; an outward
//! protocol (`docs/ARCHITECTURE.md` §12.3) is not offered yet.

#![cfg_attr(test, allow(clippy::disallowed_methods))]
// Every `stderr` line goes to the writer that owns where `stderr` points, never written by the
// thread that said it (T-TRACE-SINK-OFF-THE-CALLING-THREAD): `bt-app`'s `diagnostics::stderr_line`, or
// the road `fn main` installs in a crate below it. `stdout` is the same file in a Log run, so no
// product line goes there either. Tests: `clippy.toml`'s `allow-print-in-tests`.
#![deny(clippy::print_stderr)]
#![deny(clippy::print_stdout)]

pub mod attention;
pub mod grant;
pub mod session;
pub mod tool_face;
