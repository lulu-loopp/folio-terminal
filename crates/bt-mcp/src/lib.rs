//! **MCP over stdio: the messages, and the server loop `folio mcp` runs** (MC1; 0.5.0
//! T-05-MCP-SERVER; `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §2 "`folio mcp`'s
//! own loop", §10, §11 "the wire").
//!
//! The transport is MCP's stdio transport of protocol revision 2025-06-18: newline-delimited
//! JSON-RPC 2.0 on standard input and output, **nothing but messages on standard output**, and
//! anything else a server says on standard error
//! (<https://modelcontextprotocol.io/specification/2025-06-18/basic/transports>).
//!
//! Two halves:
//!
//! - [`message`]: JSON-RPC's request, notification and response, ids as numbers or strings kept as
//!   they came, one line each way. Both directions are here, so the hosting's client (ticket 28)
//!   reads and writes with the same types.
//! - [`server`]: [`serve_mcp`], the loop over any reader and writer. One reader — the caller's
//!   thread — never waits on an answer; one writer thread owns the output and writes each reply
//!   whole, in the order replies complete, each with its own id. What the tools are and how a call
//!   is answered is the caller's [`McpBackend`].
//!
//! **Portable, and nothing else** (`docs/ARCHITECTURE.md` §3.3, layer 1): no platform code, no
//! `#[cfg]` arm, and no thread started here — the writer's thread comes from the caller's
//! [`McpSpawn`], which in the product is `bt_platform`'s thread door. Its one workspace edge is to
//! `bt-effects`, for the worker's context the reader is lent: [`serve_mcp`]'s last wait, for the
//! writer to finish, is a worker's.

#![cfg_attr(test, allow(clippy::disallowed_methods))]
// Standard output is the MCP stream: nothing but the loop's own writer writes to it, and nothing
// here writes to standard error either. Tests: `clippy.toml`'s `allow-print-in-tests`.
#![deny(clippy::print_stderr)]
#![deny(clippy::print_stdout)]

pub mod message;
pub mod server;

pub use message::{
    INTERNAL_ERROR, INVALID_PARAMS, INVALID_REQUEST, METHOD_NOT_FOUND, McpError, McpId,
    McpIncoming, McpLineFault, PARSE_ERROR, mcp_error_line, mcp_notification_line,
    mcp_request_line, mcp_result_line, parse_mcp_line,
};
pub use server::{
    LoopFault, MAX_IN_FLIGHT, MAX_LINE_BYTES, MCP_PROTOCOL_VERSION, MCP_SPOKEN_VERSIONS,
    McpBackend, McpCallKey, McpNotifier, McpReply, McpServerInfo, McpSpawn, TOO_MANY_IN_FLIGHT,
    ToolsAsk, serve_mcp,
};
