//! **The tool endpoint's frames**, the same on every arm (MC1; 0.5.0 T-05-MCP-SERVER;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §2, "the local endpoint").
//!
//! One `folio mcp` holds one connection to the running Folio for its whole session, and several of
//! its calls may be in flight on it at once, so every frame says what it is and which request it
//! belongs to: a head line of ASCII — `<kind> <request id>\n` — and then the body, which is the
//! caller's (JSON, in `bt-app`'s `tool_wire`). The request id is the pipe's own, minted by the
//! client and unique per connection; it is neither the MCP id nor the operation id Folio mints
//! (MCN §2: three ids, three things).
//!
//! **The head comes first so a frame past the bound still says whose it was**: a receiver that
//! meets one keeps the head, throws the rest away, and hears [`ToolHeard::TooLong`] with the kind
//! and the id — so the request it belonged to is answered with an error rather than left waiting,
//! and the connection goes on.

use std::io;

/// **The most bytes one frame may carry, head and body**: four mebibytes, the bound `folio mcp`
/// reads one MCP line under (`bt_mcp::MAX_LINE_BYTES`), so a call the loop took always fits on the
/// pipe, and a hosted tool's answer as large as an MCP line does too.
pub const MAX_TOOL_FRAME_BYTES: usize = 4 * 1024 * 1024;

/// **The longest head**: the longest kind word, a space, twenty digits and a line break, with room.
pub const MAX_TOOL_FRAME_HEAD_BYTES: usize = 40;

/// **What a frame is.** The client says the first four, the server the last five.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ToolFrameKind {
    /// The client's first frame, after it has vetted the server: the credential, once.
    Hello,
    /// `tools/list`.
    List,
    /// `tools/call`.
    Call,
    /// The client cancelled a request.
    Cancel,
    /// The server took the hello.
    Welcome,
    /// The server refused the hello; the body is the reason's word.
    Refused,
    /// The answer to a `List`.
    Listed,
    /// The answer to a `Call`.
    Answered,
    /// The server's tool list changed.
    Changed,
}

impl ToolFrameKind {
    /// Every kind, in the order above.
    pub const ALL: [Self; 9] = [
        Self::Hello,
        Self::List,
        Self::Call,
        Self::Cancel,
        Self::Welcome,
        Self::Refused,
        Self::Listed,
        Self::Answered,
        Self::Changed,
    ];

    /// The kind's word on the wire.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Hello => "hello",
            Self::List => "list",
            Self::Call => "call",
            Self::Cancel => "cancel",
            Self::Welcome => "welcome",
            Self::Refused => "refused",
            Self::Listed => "listed",
            Self::Answered => "answered",
            Self::Changed => "changed",
        }
    }

    /// The kind a word names, exactly as spelled.
    #[must_use]
    pub fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }
}

/// **One frame**: its kind, its request id, its body.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolFrame {
    pub kind: ToolFrameKind,
    pub request: u64,
    pub body: Vec<u8>,
}

impl ToolFrame {
    /// A frame.
    #[must_use]
    pub fn new(kind: ToolFrameKind, request: u64, body: impl Into<Vec<u8>>) -> Self {
        Self {
            kind,
            request,
            body: body.into(),
        }
    }
}

/// **What one receive heard.**
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolHeard {
    /// A whole frame.
    Frame(ToolFrame),
    /// A frame past [`MAX_TOOL_FRAME_BYTES`], read to its end and thrown away; its head said this.
    TooLong { kind: ToolFrameKind, request: u64 },
    /// Bytes whose head is not a frame's: read to their end and thrown away.
    Garbled,
}

/// **A frame's bytes**, refused whole when they would be past the bound — never cut.
///
/// # Errors
///
/// `InvalidInput` for a frame longer than [`MAX_TOOL_FRAME_BYTES`].
pub fn encode_tool_frame(frame: &ToolFrame) -> io::Result<Vec<u8>> {
    let head = format!("{} {}\n", frame.kind.word(), frame.request);
    if head.len() + frame.body.len() > MAX_TOOL_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a frame longer than the tool endpoint's bound",
        ));
    }
    let mut bytes = Vec::with_capacity(head.len() + frame.body.len());
    bytes.extend_from_slice(head.as_bytes());
    bytes.extend_from_slice(&frame.body);
    Ok(bytes)
}

/// **A head read off the front of a frame**: its kind, its request id and where the body starts.
#[must_use]
pub fn decode_tool_frame_head(bytes: &[u8]) -> Option<(ToolFrameKind, u64, usize)> {
    let window = &bytes[..bytes.len().min(MAX_TOOL_FRAME_HEAD_BYTES)];
    let end = window.iter().position(|byte| *byte == b'\n')?;
    let head = std::str::from_utf8(&window[..end]).ok()?;
    let (word, number) = head.split_once(' ')?;
    let kind = ToolFrameKind::named(word)?;
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let request = number.parse().ok()?;
    Some((kind, request, end + 1))
}

/// **What a whole message's bytes are**: a frame, or garbled. `cut` says the receiver threw away the
/// bytes past the bound (it kept the front, so the head is still there).
#[must_use]
pub fn heard_of(mut bytes: Vec<u8>, cut: bool) -> ToolHeard {
    match decode_tool_frame_head(&bytes) {
        Some((kind, request, _)) if cut => ToolHeard::TooLong { kind, request },
        Some((kind, request, body)) => {
            bytes.drain(..body);
            ToolHeard::Frame(ToolFrame {
                kind,
                request,
                body: bytes,
            })
        }
        None => ToolHeard::Garbled,
    }
}

/// **Why a client did not get a connection.**
#[derive(Debug)]
pub enum ToolLinkFault {
    /// The name in `FOLIO_TOOL_PIPE` is not one a tool endpoint is ever given.
    NotAnEndpoint,
    /// Nothing is listening there: Folio is not running.
    Absent,
    /// Something answered that is not a Folio of this user.
    NotFolio,
    /// Folio refused the hello; the reason's word.
    Refused(String),
    /// Folio did not answer the hello in time, or answered it with something else.
    NoAnswer,
    /// Anything else the transport said.
    Failed(io::Error),
}

/// **Why a frame did not go out.**
#[derive(Debug)]
pub enum ToolSendFault {
    /// Longer than [`MAX_TOOL_FRAME_BYTES`]: refused before a byte was written, so the link
    /// stands and carries the next frame whole.
    TooLong,
    /// The transport failed while the frame went out: the peer did not take all of it in time,
    /// the link was closed, or the transport's own error. Part of the frame may have been written,
    /// and the peer would read the next frame's bytes as the rest of it, so **the link carries
    /// nothing more**: its holder closes it.
    Broken(io::Error),
}

impl From<ToolSendFault> for io::Error {
    fn from(fault: ToolSendFault) -> Self {
        match fault {
            ToolSendFault::TooLong => io::Error::new(
                io::ErrorKind::InvalidInput,
                "a frame longer than the tool endpoint's bound",
            ),
            ToolSendFault::Broken(error) => error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// **A frame read back is the frame written**, for every kind; an id's whole range survives.
    #[test]
    fn a_frame_reads_back_as_it_was_written() {
        for kind in ToolFrameKind::ALL {
            for request in [0, 1, u64::MAX] {
                let frame = ToolFrame::new(kind, request, b"{\"a\":\"b\\n\"}\n".to_vec());
                let bytes = encode_tool_frame(&frame).expect("within the bound");
                assert_eq!(heard_of(bytes, false), ToolHeard::Frame(frame));
            }
        }
    }

    /// **A head that is not a frame's is garbled**, and a cut frame still names its kind and id.
    #[test]
    fn a_bad_head_is_garbled_and_a_cut_frame_says_whose_it_was() {
        for bytes in [
            &b""[..],
            b"call\n",
            b"call 12",
            b"call x\n",
            b"call -1\n",
            b"call 1 2\n",
            b"Call 1\n",
            b"call 99999999999999999999999\n",
        ] {
            assert_eq!(
                heard_of(bytes.to_vec(), false),
                ToolHeard::Garbled,
                "{bytes:?}"
            );
        }
        assert_eq!(
            heard_of(b"answered 42\nxxxx".to_vec(), true),
            ToolHeard::TooLong {
                kind: ToolFrameKind::Answered,
                request: 42
            }
        );
    }

    /// **A frame past the bound is refused whole on the way out.**
    #[test]
    fn a_frame_past_the_bound_is_never_written() {
        let frame = ToolFrame::new(ToolFrameKind::Call, 1, vec![b'x'; MAX_TOOL_FRAME_BYTES]);
        assert!(encode_tool_frame(&frame).is_err());
        let fits = ToolFrame::new(
            ToolFrameKind::Call,
            1,
            vec![b'x'; MAX_TOOL_FRAME_BYTES - "call 1\n".len()],
        );
        assert!(encode_tool_frame(&fits).is_ok());
    }
}
