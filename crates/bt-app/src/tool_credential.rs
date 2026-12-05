//! **The tool credential a pane is given** (T2; 0.5.0 T-05-TOOL-FACE-CORE;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §3, "the credential" and "the
//! reserved names"; RS §4.7).
//!
//! A child born while Folio's tool endpoint is open is **tool-enabled**: it is minted a credential
//! of its own, 128 unguessable bits apart from its attention capability, and told it as
//! `FOLIO_TOOL_CAP`, with the endpoint's name as `FOLIO_TOOL_PIPE` (the names T6's survey fixed:
//! `docs/plans/agents/mcp-registration-survey-2026-12-03.md`; neither holds a word a vendor's
//! environment filter strips). The session registry keeps only the credential's
//! [`ToolVerifier`] — the SHA-256 of its spelling — and the raw value lives in
//! [`ChildCredentials`] only from the mint to the child's environment. A call presents the raw
//! value; [`verifier_of`] digests it, and the registry resolves the digest
//! ([`bt_workbench::session::Registry::by_tool`]). `FOLIO_ATTENTION` stays attention-only: nothing
//! here reads it, and its bits are never a tool credential.
//!
//! **The two names are the reservation's own** (MCN §3, "the reserved names"): they are laid over
//! every other layer of the child's environment (`crate::child_pane_environment`), so a copy a
//! shell profile sets, one inherited from the account or one carried from another pane is taken
//! off — on Windows by case-insensitive name — and then, for a tool-enabled child only, the new
//! pair is put in. When no endpoint is open both are absent. Tool availability does not depend on
//! the attention endpoint.
//!
//! **No endpoint opens yet**: the tool pipe (`bt_platform::tool_pipe`) and `folio mcp` are ticket
//! 23's (T-05-MCP-SERVER); opening the endpoint at Folio's start — and recording its name here
//! ([`tool_endpoint_opened`]) — is ticket 24's (T-05-MCP-PANE-TOOLS), with the host its calls
//! need. Until then every child is born without tools and both names are taken off its
//! environment.

use std::ffi::OsString;
use std::sync::OnceLock;

use bt_workbench::session::{FreshCredentials, ToolCap, ToolVerifier};

/// The variable a tool-enabled child is told its credential in.
pub(crate) const TOOL_CAP_VARIABLE: &str = "FOLIO_TOOL_CAP";

/// The variable a tool-enabled child is told the tool endpoint's name in.
pub(crate) const TOOL_PIPE_VARIABLE: &str = "FOLIO_TOOL_PIPE";

/// **What this process was told in the two variables** — the credential's and the endpoint's, in
/// that order — read here, beside their names, for `folio mcp` (`crate::mcp_server`), the one
/// process that is a pane's child rather than its parent.
pub(crate) fn tool_variables_of_this_process() -> (Option<OsString>, Option<OsString>) {
    (
        std::env::var_os(TOOL_CAP_VARIABLE),
        std::env::var_os(TOOL_PIPE_VARIABLE),
    )
}

/// The tool endpoint's name, once it is open.
static TOOL_ENDPOINT: OnceLock<&'static str> = OnceLock::new();

/// **The tool endpoint opened under `name`**: every child born from now on is tool-enabled.
#[allow(
    dead_code,
    reason = "T-05-MCP-PANE-TOOLS until 2027-01-31: ticket 24 opens the tool endpoint at Folio's start and records its name here"
)]
pub(crate) fn tool_endpoint_opened(name: &'static str) -> bool {
    TOOL_ENDPOINT.set(name).is_ok()
}

/// **The tool endpoint's name**, while it is open; `None` until ticket 24 opens it.
#[must_use]
pub(crate) fn tool_endpoint_name() -> Option<&'static str> {
    TOOL_ENDPOINT.get().copied()
}

/// **The registry's form of a credential**: the SHA-256 of its wire spelling.
#[must_use]
pub(crate) fn verifier_of(credential: ToolCap) -> ToolVerifier {
    ToolVerifier::from_digest(bt_winres::digest::sha256(credential.to_string().as_bytes()))
}

/// **The tool credential a child is to be told**, and where to call.
#[derive(Debug)]
pub(crate) struct ToldTool {
    credential: ToolCap,
    pipe: &'static str,
}

/// **One child's fresh credentials**: what the registry is handed (its attention bits and, for a
/// tool-enabled child, the tool credential's verifier), and the raw tool credential to lay into
/// the child's environment — kept no longer than that. Neither `Clone` nor `Copy`.
#[derive(Debug)]
pub(crate) struct ChildCredentials {
    pub(crate) fresh: FreshCredentials,
    pub(crate) told_tool: Option<ToldTool>,
}

/// **Mint one child's credentials**: unguessable attention bits always, and — while the tool
/// endpoint `tool_pipe` is open — tool bits of their own, drawn apart from the attention bits.
#[must_use]
pub(crate) fn mint_child_credentials(tool_pipe: Option<&'static str>) -> ChildCredentials {
    let attention = bt_platform::attention_pipe::unguessable_bits();
    let told_tool = tool_pipe.map(|pipe| ToldTool {
        credential: ToolCap::from_bits(bt_platform::attention_pipe::unguessable_bits()),
        pipe,
    });
    ChildCredentials {
        fresh: FreshCredentials {
            attention,
            tool: told_tool.as_ref().map(|told| verifier_of(told.credential)),
        },
        told_tool,
    }
}

/// **The two tool variables as the child's environment gets them**: the credential and the pipe
/// for a tool-enabled child, both taken off (`None`) otherwise — never one without the other.
#[must_use]
pub(crate) fn tool_variables(told: Option<&ToldTool>) -> [(OsString, Option<OsString>); 2] {
    [
        (
            OsString::from(TOOL_CAP_VARIABLE),
            told.map(|told| OsString::from(told.credential.to_string())),
        ),
        (
            OsString::from(TOOL_PIPE_VARIABLE),
            told.map(|told| OsString::from(told.pipe)),
        ),
    ]
}

#[cfg(test)]
#[path = "tool_credential_tests.rs"]
mod tool_credential_tests;
