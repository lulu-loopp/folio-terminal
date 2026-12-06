//! **The tool endpoint: `folio mcp`'s connection to the running Folio** — the third pipe of the
//! family, on Windows a named pipe (MC1; 0.5.0 T-05-MCP-SERVER;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §2, "the local endpoint" and "what
//! the endpoint admits, per platform").
//!
//! # What is different from the two pipes before it
//!
//! [`crate::attention_pipe`] is a doorbell: one line in, nothing back. [`crate::launch_pipe`] is one
//! request and one reply. This one is a **conversation**: a `folio mcp` holds one connection for
//! its whole MCP session, and several of its calls are in flight on it at once — a `card_ask`
//! waiting on the person while another call is answered — so both ends read and write at the same
//! time, and every frame carries its request id ([`crate::tool_frame`]). That is why each end of
//! the connection is opened **overlapped**: on a synchronous handle a read that is waiting blocks a
//! write on the same handle, and the answer the reader waits for may need that write.
//!
//! # What is shared, not restated
//!
//! The descriptor that admits only this logon session, the owned handle, the overlapped event and
//! the client's open with its impersonation level and its one retry past a busy endpoint are
//! [`crate::attention_pipe`]'s; the client's question of which process answered is
//! [`crate::launch_pipe`]'s (`vetted_server`). The name is minted the attention endpoint's way — the
//! logon session's tag and 128 unpredictable bits — so nobody learns it except
//! from `FOLIO_TOOL_PIPE`, which Folio puts only into a tool-enabled pane's environment, and a
//! client that was not told it has nothing to guess with.
//!
//! # The order is the safety
//!
//! The client connects, **asks the kernel who answered** and compares that image's name with its
//! own, and only then writes its hello — the frame that carries the tool credential. A server that
//! is not this program is never handed the credential (MCN §2; launch_conversation's rule at this
//! door). Then it waits a bounded time for the welcome or the refusal.
//!
//! # What is promised
//!
//! Nothing outside this logon session can connect (the descriptor), and nothing off this machine
//! can (`PIPE_REJECT_REMOTE_CLIENTS`). The client's check is of the answering executable's
//! **name** — a guard against talking to the wrong program by accident, not proof that a
//! same-named executable is Folio. And, as at the other two doors: this is **not** a defence
//! against a hostile process running as you (Q35, stated, not reopened).
//!
//! # Who uses which half
//!
//! `folio mcp` uses the client half ([`ToolLink::connect`]). The server half is opened by the
//! running Folio (`bt_app::tool_wire`, 0.5.0 T-05-MCP-PANE-TOOLS): the name minted on its window
//! thread with no wait ([`ToolPipeName::mint`]), so every pane born from then on is told it, and
//! the listener started on a worker ([`ToolPipe::start_named`]). For the moment between the two a
//! client finds nothing listening, and `folio mcp` answers that one request "Folio is not running"
//! and connects again at the next. The endpoint lives for the process's life, in a `static`, as
//! the attention and launch endpoints do: its retire door (`ToolPipe::retire_within`) is for
//! tests alone, and its drop only signals.
//!
//! # Whose thread waits
//!
//! Every wait here is a worker's: each operation that settles an overlapped call, and each that
//! signals the stop event, takes the worker's [`WorkerCtx`] (the thread-door programme's door
//! bodies). Only [`ToolPipe`]'s drop signals without one, and it waits for nothing.

use std::{
    io,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use windows::Win32::{
    Foundation::{
        ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_MORE_DATA, GENERIC_READ, GENERIC_WRITE,
        HANDLE, WAIT_OBJECT_0,
    },
    Storage::FileSystem::{ReadFile, WriteFile},
    System::{
        IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED},
        Pipes::{PIPE_READMODE_MESSAGE, SetNamedPipeHandleState},
        Threading::{CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects},
    },
};
use windows::core::PCWSTR;

use crate::admission::WorkerCtx;
use crate::attention_pipe::{Overlapped, OwnedHandle, open_client, wide, win32_io_error, win32_of};
use crate::launch_clock::{LaunchClock, RealClock};
use crate::tool_frame::{
    MAX_TOOL_FRAME_BYTES, MAX_TOOL_FRAME_HEAD_BYTES, ToolFrame, ToolFrameKind, ToolHeard,
    ToolLinkFault, ToolSendFault, encode_tool_frame, heard_of,
};

/// **How long a client waits for its hello to be answered**: Folio's answer is one look in the
/// session registry on its window thread, so five seconds is a window thread that is stuck, and a
/// call that waited longer would be an agent waiting on a frozen Folio.
pub const HELLO_WITHIN: Duration = Duration::from_secs(5);

/// **How long one frame may take to be written**: the other end reads on a thread of its own, so a
/// write that has not been taken in ten seconds is a peer that has stopped reading, and the
/// connection is over.
pub const SEND_WITHIN: Duration = Duration::from_secs(10);

/// **One read's piece of a message**: a frame longer than this is read in several pieces, and its
/// pieces past [`MAX_TOOL_FRAME_BYTES`] are thrown away as they come.
const READ_PIECE_BYTES: usize = 64 * 1024;

/// The name's fixed front.
const NAME_PREFIX: &str = r"\\.\pipe\folio-tool-";

/// **The tool endpoint's name**: the logon session's tag and the run's nonce — the attention
/// endpoint's scheme without its process segment. The name is minted on the window thread, where
/// asking the system for this process's id is a call the request-door guard reads as an effect,
/// and the 128 fresh bits already make it one no other endpoint has (the first instance's flag
/// refuses a name already held).
#[must_use]
pub fn tool_pipe_name(session_tag: &str, nonce: u128) -> String {
    format!("{NAME_PREFIX}{session_tag}-{nonce:032x}")
}

/// **Whether a string is a name [`tool_pipe_name`] could have written** — checked before anything is
/// opened: `FOLIO_TOOL_PIPE` arrives in an environment anything that started this process wrote,
/// and `CreateFileW` opens whatever it is handed. The grammar, not the prefix: what follows it is
/// hexadecimal digits and the separators, so a name that passes cannot carry a `\` or a `/` and
/// cannot address anything outside the local pipe namespace.
#[must_use]
pub fn names_a_tool_pipe(name: &str) -> bool {
    let Some(tail) = name.strip_prefix(NAME_PREFIX) else {
        return false;
    };
    !tail.is_empty()
        && name.len() <= 256
        && tail
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
}

/// A `Duration` as the milliseconds a Win32 wait takes.
fn milliseconds(bound: Duration) -> u32 {
    u32::try_from(bound.as_millis()).unwrap_or(INFINITE - 1)
}

/// A nameless manual-reset event, unsignalled, owned.
fn new_event() -> io::Result<OwnedHandle> {
    // SAFETY: a nameless, unowned event; the guard closes it.
    let event =
        unsafe { CreateEventW(None, true, false, PCWSTR::null()) }.map_err(win32_io_error)?;
    Ok(OwnedHandle(event))
}

/// What waiting on one operation ended on.
struct Settled {
    /// The operation's own answer, collected.
    done: windows::core::Result<()>,
    /// The bytes it moved.
    moved: u32,
    /// Whether the wait ended on the stop event or the bound rather than on the operation.
    interrupted: bool,
}

/// **Wait for one overlapped operation, or the stop, or the bound — and collect it either way.**
///
/// The buffer and the structure are the caller's and the kernel may write them until
/// `GetOverlappedResult` with `bWait` says the operation is over, so a wait that ends on the stop
/// or the bound cancels the operation and **still collects it** before this returns (the attention
/// endpoint's R2-1 rule).
fn settle(
    _worker: &WorkerCtx,
    pipe: HANDLE,
    overlapped: &OVERLAPPED,
    event: HANDLE,
    stop: HANDLE,
    within: u32,
) -> Settled {
    let handles = [event, stop];
    // SAFETY: both handles are live for the whole wait: the event is the caller's, the stop event
    // the link's.
    let answer = unsafe { WaitForMultipleObjects(&handles, false, within) };
    let interrupted = answer != WAIT_OBJECT_0;
    if interrupted {
        // SAFETY: cancelling this operation on a handle the link owns.
        unsafe {
            let _ = CancelIoEx(pipe, Some(&raw const *overlapped));
        }
    }
    let mut moved = 0u32;
    // SAFETY: the handle and the structure are still the caller's; `bWait` makes the buffer the
    // caller's again on the way out.
    let done = unsafe { GetOverlappedResult(pipe, &raw const *overlapped, &raw mut moved, true) };
    Settled {
        done,
        moved,
        interrupted,
    }
}

/// **One end of a tool connection**: the client's in `folio mcp`, or the server's for one client
/// in Folio. Any number of threads may [`send`](Self::send); one at a time
/// [`receive`](Self::receive)s; [`close`](Self::close) ends both from any thread.
pub struct ToolLink {
    pipe: OwnedHandle,
    /// Signalled by [`Self::close`]: every wait below ends on it.
    stop: OwnedHandle,
    /// How long one frame may take to be written: [`SEND_WITHIN`] unless a test says otherwise.
    send_within: Duration,
    sending: Mutex<()>,
    receiving: Mutex<()>,
}

// SAFETY: the two handles are process-wide kernel objects, usable from any thread. Every operation
// on the pipe has its own event and `OVERLAPPED`, collected before it returns; sends are serialised
// by one mutex and receives by the other, and an overlapped handle allows one of each at once.
unsafe impl Send for ToolLink {}
// SAFETY: as above; `&self` reaches the handles only through those two mutexes and `close`, which
// only signals an event.
unsafe impl Sync for ToolLink {}

impl ToolLink {
    fn over(pipe: OwnedHandle) -> io::Result<Self> {
        Ok(Self {
            pipe,
            stop: new_event()?,
            send_within: SEND_WITHIN,
            sending: Mutex::new(()),
            receiving: Mutex::new(()),
        })
    }

    /// **Connect to the endpoint `endpoint` names, prove it is a Folio, then say `hello`** — the
    /// frame that carries the tool credential — and wait [`HELLO_WITHIN`] for its answer.
    ///
    /// # Errors
    ///
    /// [`ToolLinkFault::NotAnEndpoint`] before anything is opened for a name no tool endpoint is
    /// given; [`ToolLinkFault::Absent`] when nothing listens there (Folio is not running);
    /// [`ToolLinkFault::NotFolio`] when what answered is not this program, **and nothing was
    /// written to it**; [`ToolLinkFault::Refused`] with Folio's word; [`ToolLinkFault::NoAnswer`];
    /// [`ToolLinkFault::Failed`] for anything else the transport said.
    pub fn connect(
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
    ) -> Result<Self, ToolLinkFault> {
        Self::connect_vetted(worker, endpoint, hello, |link| {
            crate::launch_pipe::vetted_server(link.pipe.0).map(drop)
        })
    }

    /// [`Self::connect`] with the question of who answered asked by `vet` — the product's is the
    /// kernel's process id and the image's name; a test's may refuse.
    pub(crate) fn connect_vetted(
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
        vet: impl FnOnce(&Self) -> io::Result<()>,
    ) -> Result<Self, ToolLinkFault> {
        match Self::handshake(worker, endpoint, hello, vet)? {
            (link, None) => Ok(link),
            (_, Some(word)) => Err(ToolLinkFault::Refused(word)),
        }
    }

    /// **[`Self::connect`], a refusal kept with its link** — a test's peer that reads Folio's
    /// `refused` and stays connected, to see Folio end the connection itself.
    ///
    /// # Errors
    ///
    /// As [`Self::connect`], but for the refusal, which is answered with the link.
    #[cfg(any(test, feature = "trust-harness"))]
    pub fn connect_keeping_a_refusal(
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
    ) -> Result<(Self, Option<String>), ToolLinkFault> {
        Self::handshake(worker, endpoint, hello, |link| {
            crate::launch_pipe::vetted_server(link.pipe.0).map(drop)
        })
    }

    /// The connect, the check, the hello and its answer: the link, and the refusal's word when
    /// Folio refused it.
    fn handshake(
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
        vet: impl FnOnce(&Self) -> io::Result<()>,
    ) -> Result<(Self, Option<String>), ToolLinkFault> {
        if !names_a_tool_pipe(endpoint) {
            return Err(ToolLinkFault::NotAnEndpoint);
        }
        // One deadline from here: the pipe opened, the hello written and its answer heard.
        let deadline = RealClock.now() + HELLO_WITHIN;
        let pipe = match open_client(
            &wide(endpoint),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            &RealClock,
        ) {
            Ok(pipe) => pipe,
            Err(error) if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND.0 as i32) => {
                return Err(ToolLinkFault::Absent);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                return Err(ToolLinkFault::NoAnswer);
            }
            Err(error) => return Err(ToolLinkFault::Failed(error)),
        };
        // A client handle starts in byte mode; the server's frames are messages.
        let mode = PIPE_READMODE_MESSAGE;
        // SAFETY: the handle is this call's; `mode` is a live local.
        unsafe { SetNamedPipeHandleState(pipe.0, Some(&raw const mode), None, None) }
            .map_err(|error| ToolLinkFault::Failed(win32_io_error(error)))?;
        let link = Self::over(pipe).map_err(ToolLinkFault::Failed)?;
        // **Who answered, before a byte is written.**
        if vet(&link).is_err() {
            return Err(ToolLinkFault::NotFolio);
        }
        // The hello is written within what is left of the handshake's deadline, not a frame's own
        // bound, and not at all once it has run out.
        let hello = encode_tool_frame(&ToolFrame::new(ToolFrameKind::Hello, 0, hello))
            .map_err(|_| ToolLinkFault::Failed(ToolSendFault::TooLong.into_error()))?;
        let left = deadline.saturating_duration_since(RealClock.now());
        if left.is_zero() {
            return Err(ToolLinkFault::NoAnswer);
        }
        match link.send_bytes_within(worker, &hello, left) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                return Err(ToolLinkFault::NoAnswer);
            }
            Err(error) => return Err(ToolLinkFault::Failed(error)),
        }
        let left = deadline.saturating_duration_since(RealClock.now());
        match link.receive_within(worker, Some(left)) {
            Ok(ToolHeard::Frame(frame)) if frame.kind == ToolFrameKind::Welcome => Ok((link, None)),
            Ok(ToolHeard::Frame(frame)) if frame.kind == ToolFrameKind::Refused => {
                let word = String::from_utf8_lossy(&frame.body).into_owned();
                Ok((link, Some(word)))
            }
            _ => Err(ToolLinkFault::NoAnswer),
        }
    }

    /// This link with each frame's write bounded by `within` instead of [`SEND_WITHIN`] — a test's
    /// way to meet the bound without waiting out the product's.
    #[cfg(any(test, feature = "trust-harness"))]
    #[must_use]
    pub fn sending_within(mut self, within: Duration) -> Self {
        self.send_within = within;
        self
    }

    /// **One frame out**, whole, within [`SEND_WITHIN`]: one write, so one wait.
    ///
    /// # Errors
    ///
    /// [`ToolSendFault::TooLong`] for a frame past [`MAX_TOOL_FRAME_BYTES`], nothing written; and
    /// [`ToolSendFault::Broken`] for a closed link, a peer that did not take the whole message in
    /// time, or the pipe's own error — part of the message may be in the pipe, and the link
    /// carries nothing more.
    pub fn send(&self, worker: &WorkerCtx, frame: &ToolFrame) -> Result<(), ToolSendFault> {
        let bytes = encode_tool_frame(frame).map_err(|_| ToolSendFault::TooLong)?;
        self.send_bytes(worker, &bytes)
            .map_err(ToolSendFault::Broken)
    }

    fn send_bytes(&self, worker: &WorkerCtx, bytes: &[u8]) -> io::Result<()> {
        self.send_bytes_within(worker, bytes, self.send_within)
    }

    /// One message out, whole, within `within` of when this sender's turn comes.
    fn send_bytes_within(
        &self,
        worker: &WorkerCtx,
        bytes: &[u8],
        within: Duration,
    ) -> io::Result<()> {
        let _turn = self.sending.lock().unwrap_or_else(PoisonError::into_inner);
        let event = Overlapped::new()?;
        let mut overlapped = Box::new(event.overlapped());
        // SAFETY: `bytes` and the boxed structure outlive the operation, which `settle` collects
        // before this returns.
        let issued =
            unsafe { WriteFile(self.pipe.0, Some(bytes), None, Some(&raw mut *overlapped)) };
        match issued {
            Ok(()) => {}
            Err(error) if win32_of(&error) == ERROR_IO_PENDING.0 => {}
            Err(error) => return Err(win32_io_error(error)),
        }
        let settled = settle(
            worker,
            self.pipe.0,
            &overlapped,
            event.handle(),
            self.stop.0,
            milliseconds(within),
        );
        match settled.done {
            Ok(()) if settled.moved as usize == bytes.len() => Ok(()),
            Ok(()) => Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "the tool endpoint took part of a frame",
            )),
            Err(_) if settled.interrupted => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "the tool endpoint's peer did not take the frame, or the link was closed",
            )),
            Err(error) => Err(win32_io_error(error)),
        }
    }

    /// **The next frame in**, waiting as long as it takes — or until [`Self::close`].
    ///
    /// # Errors
    ///
    /// The connection's end (the peer closed it, or this end did), or the pipe's own error. Every
    /// error is the end: a link that answered one is not read again.
    pub fn receive(&self, worker: &WorkerCtx) -> io::Result<ToolHeard> {
        self.receive_within(worker, None)
    }

    /// [`Self::receive`], giving up after `within` when one is given.
    fn receive_within(
        &self,
        worker: &WorkerCtx,
        within: Option<Duration>,
    ) -> io::Result<ToolHeard> {
        let _turn = self
            .receiving
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let wait = within.map_or(INFINITE, milliseconds);
        let mut kept: Vec<u8> = Vec::new();
        let mut cut = false;
        let mut piece = vec![0u8; READ_PIECE_BYTES];
        loop {
            let event = Overlapped::new()?;
            let mut overlapped = Box::new(event.overlapped());
            // SAFETY: `piece` and the boxed structure outlive the operation, which `settle`
            // collects before either is touched again.
            let issued = unsafe {
                ReadFile(
                    self.pipe.0,
                    Some(piece.as_mut_slice()),
                    None,
                    Some(&raw mut *overlapped),
                )
            };
            match issued {
                Ok(()) => {}
                Err(error)
                    if win32_of(&error) == ERROR_IO_PENDING.0
                        || win32_of(&error) == ERROR_MORE_DATA.0 => {}
                Err(error) => return Err(win32_io_error(error)),
            }
            let settled = settle(
                worker,
                self.pipe.0,
                &overlapped,
                event.handle(),
                self.stop.0,
                wait,
            );
            let more = match &settled.done {
                Ok(()) => false,
                Err(error) if win32_of(error) == ERROR_MORE_DATA.0 => true,
                Err(_) if settled.interrupted => {
                    return Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the tool link was closed, or its peer said nothing in time",
                    ));
                }
                Err(error) => return Err(win32_io_error(error.clone())),
            };
            let got = &piece[..(settled.moved as usize).min(piece.len())];
            if !cut && kept.len() + got.len() > MAX_TOOL_FRAME_BYTES {
                cut = true;
                let room = MAX_TOOL_FRAME_HEAD_BYTES.saturating_sub(kept.len());
                kept.extend_from_slice(&got[..room.min(got.len())]);
            } else if !cut {
                kept.extend_from_slice(got);
            }
            if !more {
                return Ok(heard_of(kept, cut));
            }
        }
    }

    /// **Stop talking**, as a test's peer that has stopped may: a pipe has no writing half of its
    /// own to shut, so this end is closed ([`Self::close`]) — its peer hears the end once the link
    /// is dropped. The socket arm shuts only its writing half and goes on reading.
    #[cfg(any(test, feature = "trust-harness"))]
    pub fn stop_sending(&self, worker: &WorkerCtx) {
        self.close(worker);
    }

    /// **End the link from this end**: a receive waiting anywhere returns, and every later send
    /// and receive fails. The handle itself closes when the link is dropped.
    pub fn close(&self, _worker: &WorkerCtx) {
        // SAFETY: the link owns the event; signalling it twice is signalling it once.
        unsafe {
            let _ = SetEvent(self.stop.0);
        }
    }

    /// Raw bytes as one message, past every bound — a test's way to send what no product sender
    /// can.
    #[cfg(test)]
    pub(crate) fn send_unframed(&self, worker: &WorkerCtx, bytes: &[u8]) -> io::Result<()> {
        self.send_bytes(worker, bytes)
    }
}

pub use server::{ToolPipe, ToolPipeName};

/// **The server half**: the running Folio's (`bt_app::tool_wire`, 0.5.0 T-05-MCP-PANE-TOOLS). Its
/// name is minted first, on whatever thread asks, with no wait ([`ToolPipeName::mint`]), so the
/// panes born before the listener is up are already told it; the listener is then started on a
/// worker ([`ToolPipe::start_named`]). A client that connects in between finds nothing listening —
/// `folio mcp` answers that one request "Folio is not running" and connects again at the next.
mod server {
    use std::{sync::mpsc, thread::JoinHandle, time::Duration};

    use windows::Win32::{
        Foundation::{ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE},
        Security::SECURITY_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, PIPE_ACCESS_DUPLEX,
        },
        System::{
            Pipes::{
                ConnectNamedPipe, CreateNamedPipeW, NAMED_PIPE_MODE, PIPE_READMODE_MESSAGE,
                PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_MESSAGE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
            },
            Threading::{INFINITE, SetEvent},
        },
    };
    use windows::core::PCWSTR;

    use super::{ToolLink, new_event, settle, tool_pipe_name};
    use crate::admission::WorkerCtx;
    use crate::attention_pipe::{
        Overlapped, OwnedHandle, SecurityDescriptor, SendHandle, logon_sid,
        security_descriptor_sddl, session_tag, unguessable_bits, wide, win32_io_error, win32_of,
    };
    use std::io;
    #[cfg(any(test, feature = "trust-harness"))]
    use std::path::Path;

    /// How long [`ToolPipe::start_named`] waits for its listener's first word — the first instance
    /// created, or why not. One `CreateNamedPipeW` waits for nothing, so this is the bound on a
    /// thread that was never scheduled.
    const FIRST_WORD_WITHIN: Duration = Duration::from_secs(5);

    /// The pipe's own buffers, each way: a read piece's size. A frame larger than the buffer is
    /// written whole all the same; the write simply waits for the reader to take it.
    const PIPE_BUFFER_BYTES: u32 = 64 * 1024;

    /// **Folio's tool endpoint.** Live from the moment [`ToolPipe::start_named`] returns, closed by
    /// `ToolPipe::retire_within` (tests only) — the family's explicit door (T-DROP-DOORS, D-79).
    #[must_use = "an endpoint is retired through `ToolPipe::retire_within`, never by its drop"]
    pub struct ToolPipe {
        name: String,
        stop: SendHandle,
        listener: Option<JoinHandle<()>>,
        /// Hung up when the listener leaves: `retire_within`'s wait (tests only — the
        /// product's endpoint lives in a `static` for the process's life, as its two siblings do).
        #[cfg(any(test, feature = "trust-harness"))]
        ended: mpsc::Receiver<()>,
    }

    // SAFETY: `ended` is received on only by `retire_within`, which takes the value by `self`;
    // `stop` is a kernel event signalled there and in the drop. Written out because a process-wide
    // endpoint lives in a `static`.
    unsafe impl Sync for ToolPipe {}

    /// **The tool endpoint's name, minted before it listens** — `FOLIO_TOOL_PIPE`'s value: the
    /// logon session's tag and 128 fresh bits ([`tool_pipe_name`]).
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct ToolPipeName(String);

    impl ToolPipeName {
        /// **The endpoint's name for the data directory `claim` holds**, minted with no wait: a
        /// pipe's name does not depend on the directory (the Unix arm's socket does), only on
        /// the logon session and fresh bits.
        ///
        /// # Errors
        ///
        /// As [`Self::mint`].
        pub fn of_claim(_claim: &crate::instance::DataDirectoryClaim) -> io::Result<Self> {
            Self::mint(std::path::Path::new(""))
        }

        /// **Mint this process's endpoint name**, waiting for nothing. `directory` is the Unix
        /// arm's (the socket lives under it); a pipe needs none.
        ///
        /// # Errors
        ///
        /// A token with no logon SID: there is no principal to admit, so no endpoint (never a
        /// default descriptor).
        pub fn mint(_directory: &std::path::Path) -> io::Result<Self> {
            let Some(sid) = logon_sid() else {
                return Err(no_logon_session());
            };
            Ok(Self(tool_pipe_name(&session_tag(&sid), unguessable_bits())))
        }

        /// The name, as a pane's environment is told it.
        #[must_use]
        pub fn as_str(&self) -> &str {
            &self.0
        }
    }

    /// The refusal for a token with no logon session.
    fn no_logon_session() -> io::Error {
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "this process's token has no logon session, so the tool endpoint has no principal",
        )
    }

    impl ToolPipe {
        /// **Mint a name and start listening on it** — [`ToolPipeName::mint`] then
        /// [`Self::start_named`], for a test that needs no name before the listener.
        ///
        /// # Errors
        ///
        /// As the two.
        #[cfg(any(test, feature = "trust-harness"))]
        pub fn start(
            worker: &WorkerCtx,
            directory: &Path,
            on_link: impl FnMut(ToolLink) + Send + 'static,
        ) -> io::Result<Self> {
            Self::start_named(worker, ToolPipeName::mint(directory)?, on_link)
        }

        /// **Open the tool endpoint under `name` and start listening**: the logon session's
        /// descriptor, message mode, remote clients rejected, as many instances as clients, and
        /// the first instance a check that nobody holds the name already. Each connected client is
        /// handed to `on_link` on the listener's thread, which must not wait on it: it gives the
        /// link to a thread of its own (the server's reads, writes and the hello's answer are its
        /// caller's).
        ///
        /// # Errors
        ///
        /// A token with no logon SID (no endpoint, never a default descriptor), or the kernel's
        /// refusal.
        pub fn start_named(
            _worker: &WorkerCtx,
            name: ToolPipeName,
            on_link: impl FnMut(ToolLink) + Send + 'static,
        ) -> io::Result<Self> {
            let Some(sid) = logon_sid() else {
                return Err(no_logon_session());
            };
            let ToolPipeName(name) = name;
            let descriptor = SecurityDescriptor::from_sddl(&security_descriptor_sddl(&sid))?;
            let stop = SendHandle(new_event()?.into_raw());
            let (armed, first_word) = mpsc::channel::<io::Result<()>>();
            #[cfg(any(test, feature = "trust-harness"))]
            let (alive, ended) = mpsc::channel::<()>();
            let listener_name = name.clone();
            let listener = crate::spawn_at_priority(
                "folio-tool-endpoint",
                crate::ThreadPriority::Normal,
                move |ctx| {
                    #[cfg(any(test, feature = "trust-harness"))]
                    let _alive = alive;
                    listen(ctx, &listener_name, &descriptor, stop, &armed, on_link);
                },
            );
            let listener = match listener {
                Ok(listener) => listener,
                Err(error) => {
                    drop(OwnedHandle(stop.0));
                    return Err(error);
                }
            };
            match crate::listener_says_within(&first_word, FIRST_WORD_WITHIN) {
                Ok(Ok(())) => Ok(Self {
                    name,
                    stop,
                    listener: Some(listener),
                    #[cfg(any(test, feature = "trust-harness"))]
                    ended,
                }),
                // The listener said why and returned: nothing of it is left to wait for.
                Ok(Err(error)) => {
                    drop(listener);
                    drop(OwnedHandle(stop.0));
                    Err(error)
                }
                Err(_) => {
                    // SAFETY: the event is this endpoint's; the listener may still wait on it, so
                    // it is the process's to close.
                    unsafe {
                        let _ = SetEvent(stop.0);
                    }
                    Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "the tool endpoint's listener did not start",
                    ))
                }
            }
        }

        /// The name this endpoint listens on — `FOLIO_TOOL_PIPE`'s value.
        #[must_use]
        pub fn name(&self) -> &str {
            &self.name
        }

        /// **The door: stop listening and wait — up to `bound` — for the listener to leave.**
        /// Answers whether it left in time. Links already handed out are their owners' to close.
        /// Tests only: Folio's endpoint lives for the process's life, as its two siblings do.
        #[cfg(any(test, feature = "trust-harness"))]
        pub fn retire_within(mut self, _worker: &WorkerCtx, bound: Duration) -> bool {
            // SAFETY: the event is this endpoint's.
            unsafe {
                let _ = SetEvent(self.stop.0);
            }
            let left = match self.listener.take() {
                Some(listener) => match crate::listener_says_within(&self.ended, bound) {
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        let _ = listener.join();
                        true
                    }
                    Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => false,
                },
                None => true,
            };
            if left {
                drop(OwnedHandle(self.stop.0));
            }
            left
        }
    }

    impl Drop for ToolPipe {
        /// Waits for nothing: tells the listener to stop, lets it go, and says so once.
        fn drop(&mut self) {
            if let Some(listener) = self.listener.take() {
                // SAFETY: the event is this endpoint's; the listener may still wait on it, so it
                // is the process's to close.
                unsafe {
                    let _ = SetEvent(self.stop.0);
                }
                drop(listener);
                crate::door_skipped::say(
                    "the tool endpoint (`ToolPipe`)",
                    "its retire door",
                    "its listener was told to stop and let go of, and its stop event is the \
                     process's to close",
                );
            }
        }
    }

    /// One listening instance: created, and a connect put on it.
    fn create_instance(
        wide_name: &[u16],
        attributes: &SECURITY_ATTRIBUTES,
        first: bool,
    ) -> io::Result<OwnedHandle> {
        let mut flags = PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED;
        if first {
            // A check rather than a flag: it fails if the name already exists, so nobody who took
            // this name before us is ever handed a client.
            flags |= FILE_FLAG_FIRST_PIPE_INSTANCE;
        }
        // SAFETY: `wide_name` is NUL-terminated and outlives the call; `attributes` points at a
        // descriptor the listener keeps alive for its whole life.
        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(wide_name.as_ptr()),
                flags,
                NAMED_PIPE_MODE(
                    PIPE_TYPE_MESSAGE.0
                        | PIPE_READMODE_MESSAGE.0
                        | PIPE_WAIT.0
                        | PIPE_REJECT_REMOTE_CLIENTS.0,
                ),
                PIPE_UNLIMITED_INSTANCES,
                PIPE_BUFFER_BYTES,
                PIPE_BUFFER_BYTES,
                0,
                Some(&raw const *attributes),
            )
        };
        if pipe == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle(pipe))
    }

    /// **Wait for a client on `pipe`**: `true` once one is connected, `false` when told to stop.
    fn await_a_client(
        worker: &WorkerCtx,
        pipe: &OwnedHandle,
        stop: SendHandle,
    ) -> io::Result<bool> {
        let event = Overlapped::new()?;
        let mut overlapped = Box::new(event.overlapped());
        // SAFETY: the boxed structure outlives the operation, which is collected below on every
        // path.
        let issued = unsafe { ConnectNamedPipe(pipe.0, Some(&raw mut *overlapped)) };
        match issued {
            Ok(()) => return Ok(true),
            // Already attached in the moment between the create and the connect; `ERROR_NO_DATA`
            // is a client that came and already went — its link's first read says so.
            Err(error)
                if win32_of(&error) == ERROR_PIPE_CONNECTED.0
                    || win32_of(&error) == ERROR_NO_DATA.0 =>
            {
                return Ok(true);
            }
            Err(error) if win32_of(&error) == ERROR_IO_PENDING.0 => {}
            Err(error) => return Err(win32_io_error(error)),
        }
        let settled = settle(
            worker,
            pipe.0,
            &overlapped,
            event.handle(),
            stop.0,
            INFINITE,
        );
        if settled.interrupted {
            return Ok(false);
        }
        settled.done.map_err(win32_io_error)?;
        Ok(true)
    }

    /// **The listener**: one instance waiting at a time, each connected client handed over and a
    /// fresh instance put up behind it, until told to stop.
    fn listen(
        worker: &WorkerCtx,
        name: &str,
        descriptor: &SecurityDescriptor,
        stop: SendHandle,
        armed: &mpsc::Sender<io::Result<()>>,
        mut on_link: impl FnMut(ToolLink),
    ) {
        let attributes = descriptor.attributes();
        let wide_name = wide(name);
        let mut first = true;
        loop {
            let pipe = match create_instance(&wide_name, &attributes, first) {
                Ok(pipe) => pipe,
                Err(error) => {
                    if first {
                        let _ = armed.send(Err(error));
                    }
                    return;
                }
            };
            if first {
                let _ = armed.send(Ok(()));
                first = false;
            }
            match await_a_client(worker, &pipe, stop) {
                Ok(true) => match ToolLink::over(pipe) {
                    Ok(link) => on_link(link),
                    Err(_) => return,
                },
                Ok(false) | Err(_) => return,
            }
        }
    }
}

#[cfg(test)]
#[path = "tool_pipe_tests.rs"]
mod tests;
