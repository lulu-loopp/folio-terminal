//! **The tool endpoint on a platform with neither a pipe namespace nor a socket to bind** — the
//! third arm, on `launch_pipe_portable.rs`'s footing: there is no channel, and it says so. A
//! `folio mcp` here finds no Folio ([`ToolLinkFault::Failed`] with `Unsupported`), and a Folio here
//! opens no endpoint, so no pane is ever told a `FOLIO_TOOL_PIPE`.

#[cfg(any(test, feature = "trust-harness"))]
use std::path::Path;
use std::{io, time::Duration};

use crate::admission::WorkerCtx;
use crate::tool_frame::{ToolFrame, ToolHeard, ToolLinkFault, ToolSendFault};

/// The Windows arm's bound, unchanged: wire policy, not the transport's.
pub const HELLO_WITHIN: Duration = Duration::from_secs(5);

/// The Windows arm's bound, unchanged.
pub const SEND_WITHIN: Duration = Duration::from_secs(10);

fn absent() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "this platform has no tool endpoint",
    )
}

/// No name is a tool endpoint's here.
#[must_use]
pub fn names_a_tool_pipe(_name: &str) -> bool {
    false
}

/// One end of a connection that is never made.
pub struct ToolLink(());

impl ToolLink {
    /// There is no endpoint to connect to.
    ///
    /// # Errors
    ///
    /// Always: [`ToolLinkFault::NotAnEndpoint`].
    pub fn connect(
        _worker: &WorkerCtx,
        _endpoint: &str,
        _hello: &[u8],
    ) -> Result<Self, ToolLinkFault> {
        Err(ToolLinkFault::NotAnEndpoint)
    }

    /// There is no endpoint to connect to.
    ///
    /// # Errors
    ///
    /// Always: [`ToolLinkFault::NotAnEndpoint`].
    #[cfg(any(test, feature = "trust-harness"))]
    pub fn connect_keeping_a_refusal(
        _worker: &WorkerCtx,
        _endpoint: &str,
        _hello: &[u8],
    ) -> Result<(Self, Option<String>), ToolLinkFault> {
        Err(ToolLinkFault::NotAnEndpoint)
    }

    /// The link unchanged: it never writes.
    #[cfg(any(test, feature = "trust-harness"))]
    #[must_use]
    pub fn sending_within(self, _within: Duration) -> Self {
        self
    }

    /// Nothing: the link never writes.
    #[cfg(any(test, feature = "trust-harness"))]
    pub fn stop_sending(&self, _worker: &WorkerCtx) {}

    /// # Errors
    ///
    /// Always [`ToolSendFault::Broken`], `Unsupported`.
    pub fn send(&self, _worker: &WorkerCtx, _frame: &ToolFrame) -> Result<(), ToolSendFault> {
        Err(ToolSendFault::Broken(absent()))
    }

    /// # Errors
    ///
    /// Always `Unsupported`.
    pub fn receive(&self, _worker: &WorkerCtx) -> io::Result<ToolHeard> {
        Err(absent())
    }

    /// Nothing to close.
    pub fn close(&self, _worker: &WorkerCtx) {}
}

/// An endpoint that is never opened: a Folio here mints no name, so no pane is told one.
pub struct ToolPipe(());

/// A name that is never minted.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolPipeName(());

impl ToolPipeName {
    /// # Errors
    ///
    /// Always `Unsupported`: there is no endpoint to name.
    pub fn of_claim(_claim: &crate::instance::DataDirectoryClaim) -> io::Result<Self> {
        Err(absent())
    }

    /// # Errors
    ///
    /// Always `Unsupported`: there is no endpoint to name.
    #[cfg(any(test, feature = "trust-harness"))]
    pub fn mint(_directory: &std::path::Path) -> io::Result<Self> {
        Err(absent())
    }

    /// Never reached: no name exists.
    #[must_use]
    pub fn as_str(&self) -> &str {
        ""
    }
}

impl ToolPipe {
    /// # Errors
    ///
    /// Always `Unsupported`.
    #[cfg(any(test, feature = "trust-harness"))]
    pub fn start(
        _worker: &WorkerCtx,
        _directory: &Path,
        _on_link: impl FnMut(ToolLink) + Send + 'static,
    ) -> io::Result<Self> {
        Err(absent())
    }

    /// # Errors
    ///
    /// Always `Unsupported`.
    pub fn start_named(
        _worker: &WorkerCtx,
        _name: ToolPipeName,
        _on_link: impl FnMut(ToolLink) + Send + 'static,
    ) -> io::Result<Self> {
        Err(absent())
    }

    /// Never reached: no endpoint exists.
    #[must_use]
    pub fn name(&self) -> &str {
        ""
    }

    /// Nothing to retire.
    #[cfg(any(test, feature = "trust-harness"))]
    #[must_use]
    pub fn retire_within(self, _worker: &WorkerCtx, _bound: Duration) -> bool {
        true
    }
}
