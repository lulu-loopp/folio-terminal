//! **The tool endpoint on a platform with neither a pipe namespace nor a socket to bind** — the
//! third arm, on `launch_pipe_portable.rs`'s footing: there is no channel, and it says so. A
//! `folio mcp` here finds no Folio ([`ToolLinkFault::Failed`] with `Unsupported`), and a Folio here
//! opens no endpoint, so no pane is ever told a `FOLIO_TOOL_PIPE`.

use std::{io, path::Path, time::Duration};

use crate::tool_frame::{ToolFrame, ToolHeard, ToolLinkFault};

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
    pub fn connect(_endpoint: &str, _hello: &[u8]) -> Result<Self, ToolLinkFault> {
        Err(ToolLinkFault::NotAnEndpoint)
    }

    /// # Errors
    ///
    /// Always `Unsupported`.
    pub fn send(&self, _frame: &ToolFrame) -> io::Result<()> {
        Err(absent())
    }

    /// # Errors
    ///
    /// Always `Unsupported`.
    pub fn receive(&self) -> io::Result<ToolHeard> {
        Err(absent())
    }

    /// Nothing to close.
    pub fn close(&self) {}
}

/// An endpoint that is never opened.
pub struct ToolPipe(());

impl ToolPipe {
    /// # Errors
    ///
    /// Always `Unsupported`.
    pub fn start(
        _directory: &Path,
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
    #[must_use]
    pub fn retire_within(self, _bound: Duration) -> bool {
        true
    }
}
