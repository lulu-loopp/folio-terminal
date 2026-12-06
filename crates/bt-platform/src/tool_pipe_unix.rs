//! **The tool endpoint, where the kernel names doors with paths** — `folio mcp`'s connection to
//! the running Folio over a Unix socket (MC1; 0.5.0 T-05-MCP-SERVER;
//! `docs/plans/design/folio-mcp-and-connectors-2026-11-30.md` §2, "what the endpoint admits, per
//! platform").
//!
//! The conversation is the Windows arm's (`tool_pipe.rs`): one connection per MCP session, both
//! ends reading and writing at once, every frame carrying its request id ([`crate::tool_frame`]),
//! and the client asking who answered before it writes the hello that carries the credential. What
//! changes is what Win32 answered:
//!
//! * **A name.** The endpoint is a path: `<tag>.tool.sock` in the private runtime directory, beside
//!   the launch and attention sockets of the same data directory
//!   ([`crate::instance::tool_socket_path`]), so it fits `sun_path` whatever the data directory's
//!   own length. It is not secret — the credential is the secret — and a stale one left by a Folio
//!   that died is unlinked under the data directory's claim, with the other two
//!   (`crate::instance::try_claim_data_directory`).
//! * **A boundary.** The directory is `0700` and the socket `0600`, so the principal is **the
//!   user** — a second login of the same user, a launch agent, another console are all inside it.
//!   That is wider than the Windows descriptor's logon session and is stated, not substituted
//!   (MCN §2, revision (l)). Both ends ask the kernel who is at the other end: the server refuses a
//!   peer running as another user, and the client — before a byte of the hello — refuses an
//!   endpoint file that is not a socket of this user with mode `0600`, and a peer whose uid is not
//!   this user's or whose executable is not this program ([`crate::launch_pipe`]'s two checks).
//!   The name check is a guard against the wrong program by accident, not proof; and this is
//!   **not** a defence against a hostile process running as you.
//! * **A framing.** A stream socket has no messages, so each frame is four bytes of big-endian
//!   length and then that many bytes; a length past [`MAX_TOOL_FRAME_BYTES`] is read to its end and
//!   thrown away, its head kept ([`ToolHeard::TooLong`]).

use std::{
    io,
    net::Shutdown,
    os::unix::{io::AsRawFd, net::UnixStream},
    path::Path,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use crate::admission::WorkerCtx;
use crate::launch_clock::{LaunchClock, RealClock};

use crate::tool_frame::{
    MAX_TOOL_FRAME_BYTES, MAX_TOOL_FRAME_HEAD_BYTES, ToolFrame, ToolFrameKind, ToolHeard,
    ToolLinkFault, ToolSendFault, encode_tool_frame, heard_of,
};

/// **How long a client waits for its hello to be answered** — the Windows arm's number and reason.
pub const HELLO_WITHIN: Duration = Duration::from_secs(5);

/// **How long one frame may take to be written** — the Windows arm's number and reason.
pub const SEND_WITHIN: Duration = Duration::from_secs(10);

/// The most bytes of a frame past the bound read at once on the way to its end.
const DRAIN_PIECE_BYTES: usize = 64 * 1024;

/// A send that never raises `SIGPIPE` where the flag exists; elsewhere the process ignores it.
#[cfg(any(target_os = "linux", target_os = "android"))]
const SEND_FLAGS: libc::c_int = libc::MSG_NOSIGNAL;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SEND_FLAGS: libc::c_int = 0;

/// **Whether a string is a path the tool endpoint is ever bound at**: absolute, ending in the
/// tool socket's suffix, and short enough for `sun_path` — checked before anything is opened.
#[must_use]
pub fn names_a_tool_pipe(name: &str) -> bool {
    let path = Path::new(name);
    path.is_absolute()
        && path
            .file_name()
            .and_then(|file| file.to_str())
            .is_some_and(|file| {
                file.len() > crate::instance::TOOL_SOCKET_SUFFIX.len()
                    && file.ends_with(crate::instance::TOOL_SOCKET_SUFFIX)
            })
        && crate::instance::fits_a_socket_path(path)
}

/// The error a wait past its deadline answers.
fn out_of_time() -> io::Error {
    io::Error::new(
        io::ErrorKind::TimedOut,
        "the tool endpoint's peer did not finish in time",
    )
}

/// **Connect to the socket at `path` by `deadline`**, read on `clock`.
///
/// Linux keeps a blocking connect to a listener whose backlog is full waiting for room, with no
/// bound but the socket's `SO_SNDTIMEO`; a non-blocking one is refused `EAGAIN` there, and a
/// `poll` answers that unconnected socket as writable at once, so there is nothing to wait on but
/// the kernel's own wait. The connect is made blocking under `SO_SNDTIMEO` set to what is left of
/// the deadline, so the kernel lets go when the listener takes the connection or when the bound
/// runs out (`EAGAIN`, answered here as the deadline's). A signal that breaks the wait off connects
/// again under what is left. The option stays on the socket; every later write is non-blocking
/// ([`ToolLink::over`]), which it does not touch.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn connect_by(
    _worker: &WorkerCtx,
    path: &Path,
    deadline: Instant,
    clock: &dyn LaunchClock,
) -> io::Result<UnixStream> {
    use std::os::{
        fd::{FromRawFd, OwnedFd},
        unix::ffi::OsStrExt,
    };
    // SAFETY: plain arguments; the descriptor is checked before anything owns it.
    let descriptor =
        unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM | libc::SOCK_CLOEXEC, 0) };
    if descriptor < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: the descriptor was just made and nothing else holds it.
    let socket = unsafe { OwnedFd::from_raw_fd(descriptor) };
    // SAFETY: an all-zero `sockaddr_un` is a valid, empty address.
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let name = path.as_os_str().as_bytes();
    // The caller checked the path fits `sun_path` with its terminating zero
    // ([`names_a_tool_pipe`]); the zeroed tail is that zero.
    for (slot, byte) in address.sun_path.iter_mut().zip(name) {
        *slot = *byte as libc::c_char;
    }
    let length =
        (std::mem::offset_of!(libc::sockaddr_un, sun_path) + name.len() + 1) as libc::socklen_t;
    loop {
        let left = deadline.saturating_duration_since(clock.now());
        if left.is_zero() {
            return Err(out_of_time());
        }
        // Rounded up to a whole microsecond: a zero `timeval` would be no bound at all.
        let micros = left.as_nanos().div_ceil(1000);
        let bound = libc::timeval {
            tv_sec: libc::time_t::try_from(micros / 1_000_000).unwrap_or(libc::time_t::MAX),
            tv_usec: (micros % 1_000_000) as libc::suseconds_t,
        };
        // SAFETY: `bound` is a live local of the size given.
        let set = unsafe {
            libc::setsockopt(
                descriptor,
                libc::SOL_SOCKET,
                libc::SO_SNDTIMEO,
                (&raw const bound).cast(),
                std::mem::size_of::<libc::timeval>() as libc::socklen_t,
            )
        };
        if set != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `address` is a live local and `length` is no longer than it.
        let connected = unsafe {
            libc::connect(
                descriptor,
                (&raw const address).cast::<libc::sockaddr>(),
                length,
            )
        };
        if connected == 0 {
            return Ok(UnixStream::from(socket));
        }
        let error = io::Error::last_os_error();
        match error.kind() {
            io::ErrorKind::Interrupted => {}
            io::ErrorKind::WouldBlock => return Err(out_of_time()),
            _ => return Err(error),
        }
    }
}

/// **Connect to the socket at `path`** — at once, whatever the listener's backlog: Darwin, as the
/// BSDs do, refuses a connection to a listener whose backlog is full (`ECONNREFUSED`) rather than
/// waiting for room, blocking or not, so a connect there has nothing to wait out.
#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn connect_by(
    _worker: &WorkerCtx,
    path: &Path,
    _deadline: Instant,
    _clock: &dyn LaunchClock,
) -> io::Result<UnixStream> {
    UnixStream::connect(path)
}

/// **One end of a tool connection** — the Windows arm's contract: any number of senders, one
/// receiver at a time, [`close`](Self::close) from any thread.
///
/// **A bound is a deadline, not an inactivity wait.** The socket is non-blocking and every wait is
/// one `poll`, so each read or write takes only what is there. A bounded operation — every send,
/// and the hello's answer — reads one deadline on the link's clock when it begins and carries it
/// through the length, the body and the drain of a frame past the bound, each `poll` of what is
/// left of it: a peer that keeps making progress byte by byte meets the same deadline as one that
/// says nothing. An unbounded receive's `poll` has no bound and ends on the peer's word, its end,
/// or [`Self::close`]. No timeout option is set: Darwin refuses `SO_RCVTIMEO` (`EINVAL`) on a
/// socket whose peer has closed, while a read there still returns every byte the peer wrote
/// before it closed, and a `poll` answers that socket as readable. Nor is a send's own flag
/// trusted to keep it from blocking: Darwin's `send` on a blocking Unix socket waits for room
/// whatever `MSG_DONTWAIT` says.
pub struct ToolLink {
    stream: UnixStream,
    /// The clock every deadline is read and waited on: the real one in the product.
    clock: Arc<dyn LaunchClock>,
    /// How long one frame may take to be written: [`SEND_WITHIN`] unless a test says otherwise.
    send_within: Duration,
    sending: Mutex<()>,
    receiving: Mutex<()>,
}

impl ToolLink {
    fn over(stream: UnixStream, clock: Arc<dyn LaunchClock>) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        Ok(Self {
            stream,
            clock,
            send_within: SEND_WITHIN,
            sending: Mutex::new(()),
            receiving: Mutex::new(()),
        })
    }

    /// **Connect to the endpoint at `endpoint`, prove it is a Folio of this user, then say
    /// `hello`** — the connection made and the answer heard within [`HELLO_WITHIN`] of the start.
    ///
    /// # Errors
    ///
    /// The Windows arm's list: [`ToolLinkFault::NotAnEndpoint`] before anything is opened;
    /// [`ToolLinkFault::Absent`] when no socket is there or nothing listens on it (Folio is not
    /// running), and on Darwin when its backlog is full, which the kernel answers alike;
    /// [`ToolLinkFault::NotFolio`] for an endpoint file or a peer that fails the checks, **with
    /// nothing written**; [`ToolLinkFault::Refused`]; [`ToolLinkFault::NoAnswer`], also for a
    /// connection Linux kept waiting on a full backlog past the bound; [`ToolLinkFault::Failed`].
    pub fn connect(
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
    ) -> Result<Self, ToolLinkFault> {
        Self::connect_vetted(worker, endpoint, hello, |link| {
            crate::launch_pipe::vetted_peer(&link.stream).map(drop)
        })
    }

    /// [`Self::connect`] with the peer's question asked by `vet`.
    pub(crate) fn connect_vetted(
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
        vet: impl FnOnce(&Self) -> io::Result<()>,
    ) -> Result<Self, ToolLinkFault> {
        Self::connect_on(worker, endpoint, hello, vet, Arc::new(RealClock))
    }

    /// [`Self::connect_vetted`] with the link's deadlines read on `clock`.
    pub(crate) fn connect_on(
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
        vet: impl FnOnce(&Self) -> io::Result<()>,
        clock: Arc<dyn LaunchClock>,
    ) -> Result<Self, ToolLinkFault> {
        match Self::handshake(worker, endpoint, hello, vet, clock)? {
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
        Self::handshake(
            worker,
            endpoint,
            hello,
            |link| crate::launch_pipe::vetted_peer(&link.stream).map(drop),
            Arc::new(RealClock),
        )
    }

    /// The connect, the checks, the hello and its answer: the link, and the refusal's word when
    /// Folio refused it.
    fn handshake(
        worker: &WorkerCtx,
        endpoint: &str,
        hello: &[u8],
        vet: impl FnOnce(&Self) -> io::Result<()>,
        clock: Arc<dyn LaunchClock>,
    ) -> Result<(Self, Option<String>), ToolLinkFault> {
        if !names_a_tool_pipe(endpoint) {
            return Err(ToolLinkFault::NotAnEndpoint);
        }
        let path = Path::new(endpoint);
        match std::fs::symlink_metadata(path) {
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Err(ToolLinkFault::Absent);
            }
            Err(error) => return Err(ToolLinkFault::Failed(error)),
        }
        if crate::launch_pipe::vetted_endpoint(path).is_err() {
            return Err(ToolLinkFault::NotFolio);
        }
        // One deadline from here: the connection made, the hello said and its answer heard.
        let deadline = clock.now() + HELLO_WITHIN;
        let stream = match connect_by(worker, path, deadline, clock.as_ref()) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                ) =>
            {
                return Err(ToolLinkFault::Absent);
            }
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                return Err(ToolLinkFault::NoAnswer);
            }
            Err(error) => return Err(ToolLinkFault::Failed(error)),
        };
        let link = Self::over(stream, clock).map_err(ToolLinkFault::Failed)?;
        // **Who answered, before a byte is written** — on Darwin the peer's pid is answered only
        // while the connection stands, which is now.
        if vet(&link).is_err() {
            return Err(ToolLinkFault::NotFolio);
        }
        // The hello is written by the handshake's deadline, not a frame's own: none of it once
        // the connect and the check have spent the allowance, and only what is left of it for a
        // peer that takes it slowly.
        let hello = encode_tool_frame(&ToolFrame::new(ToolFrameKind::Hello, 0, hello))
            .map_err(|_| ToolLinkFault::Failed(ToolSendFault::TooLong.into_error()))?;
        match link.send_bytes_by(worker, &hello, Some(deadline)) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::TimedOut => {
                return Err(ToolLinkFault::NoAnswer);
            }
            Err(error) => return Err(ToolLinkFault::Failed(error)),
        }
        match link.receive_by(worker, Some(deadline)) {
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

    /// **One frame out**, length first, the whole of it within [`SEND_WITHIN`] of its start.
    ///
    /// # Errors
    ///
    /// [`ToolSendFault::TooLong`] for a frame past [`MAX_TOOL_FRAME_BYTES`], nothing written; and
    /// [`ToolSendFault::Broken`] for a closed link, a peer that did not take the whole frame in
    /// time, or the socket's own error — part of the frame may be written, and the link carries
    /// nothing more.
    pub fn send(&self, worker: &WorkerCtx, frame: &ToolFrame) -> Result<(), ToolSendFault> {
        let bytes = encode_tool_frame(frame).map_err(|_| ToolSendFault::TooLong)?;
        self.send_bytes(worker, &bytes)
            .map_err(ToolSendFault::Broken)
    }

    fn send_bytes(&self, worker: &WorkerCtx, bytes: &[u8]) -> io::Result<()> {
        self.send_bytes_by(worker, bytes, None)
    }

    /// **One frame's bytes out, length first, by `deadline`** — or, with none given, within the
    /// link's own send bound of when this sender's turn comes. A deadline already reached writes
    /// nothing ([`Self::ready_by`]).
    fn send_bytes_by(
        &self,
        worker: &WorkerCtx,
        bytes: &[u8],
        deadline: Option<Instant>,
    ) -> io::Result<()> {
        let Ok(length) = u32::try_from(bytes.len()) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a frame longer than the tool endpoint's bound",
            ));
        };
        let _turn = self.sending.lock().unwrap_or_else(PoisonError::into_inner);
        let deadline = deadline.unwrap_or_else(|| self.clock.now() + self.send_within);
        self.write_all_by(worker, &length.to_be_bytes(), deadline)?;
        self.write_all_by(worker, bytes, deadline)
    }

    /// **The next frame in**, waiting as long as it takes — or until [`Self::close`].
    ///
    /// # Errors
    ///
    /// The connection's end, or the socket's own error; every error is the end.
    pub fn receive(&self, worker: &WorkerCtx) -> io::Result<ToolHeard> {
        self.receive_by(worker, None)
    }

    /// [`Self::receive`], the whole frame by `deadline` when one is given.
    fn receive_by(&self, worker: &WorkerCtx, deadline: Option<Instant>) -> io::Result<ToolHeard> {
        let _turn = self
            .receiving
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut length = [0u8; 4];
        self.read_exact_by(worker, &mut length, deadline)?;
        let length = u32::from_be_bytes(length) as usize;
        if length <= MAX_TOOL_FRAME_BYTES {
            let mut bytes = vec![0u8; length];
            self.read_exact_by(worker, &mut bytes, deadline)?;
            return Ok(heard_of(bytes, false));
        }
        let mut head = vec![0u8; MAX_TOOL_FRAME_HEAD_BYTES];
        self.read_exact_by(worker, &mut head, deadline)?;
        let mut rest = length - MAX_TOOL_FRAME_HEAD_BYTES;
        let mut piece = vec![0u8; DRAIN_PIECE_BYTES.min(rest)];
        while rest > 0 {
            let want = piece.len().min(rest);
            match self.read_by(worker, &mut piece[..want], deadline)? {
                0 => return Err(ended_inside_a_frame()),
                read => rest -= read,
            }
        }
        Ok(heard_of(head, true))
    }

    /// Fill `buffer`, by `deadline` when one is given.
    fn read_exact_by(
        &self,
        worker: &WorkerCtx,
        buffer: &mut [u8],
        deadline: Option<Instant>,
    ) -> io::Result<()> {
        let mut filled = 0;
        while filled < buffer.len() {
            match self.read_by(worker, &mut buffer[filled..], deadline)? {
                0 => return Err(ended_inside_a_frame()),
                read => filled += read,
            }
        }
        Ok(())
    }

    /// **Some bytes in**: a wait for the socket — of what is left of `deadline`, or without a
    /// bound when none is given — then what is there. 0 is the end.
    fn read_by(
        &self,
        worker: &WorkerCtx,
        buffer: &mut [u8],
        deadline: Option<Instant>,
    ) -> io::Result<usize> {
        loop {
            self.ready_by(worker, libc::POLLIN, deadline)?;
            // SAFETY: the buffer is this call's for its whole length; the descriptor is the
            // link's, open while it lives.
            let read = unsafe {
                libc::recv(
                    self.stream.as_raw_fd(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    0,
                )
            };
            match usize::try_from(read) {
                Ok(read) => return Ok(read),
                Err(_) => again_or(io::Error::last_os_error())?,
            }
        }
    }

    /// **All of `bytes` out by `deadline`**: each wait for room of what is left of it, each write
    /// of what the socket takes then.
    fn write_all_by(&self, worker: &WorkerCtx, bytes: &[u8], deadline: Instant) -> io::Result<()> {
        let mut left = bytes;
        while !left.is_empty() {
            self.ready_by(worker, libc::POLLOUT, Some(deadline))?;
            // SAFETY: the bytes are this call's for their whole length; the descriptor is the
            // link's, open while it lives.
            let sent = unsafe {
                libc::send(
                    self.stream.as_raw_fd(),
                    left.as_ptr().cast(),
                    left.len(),
                    SEND_FLAGS,
                )
            };
            match usize::try_from(sent) {
                Ok(sent) => left = &left[sent..],
                Err(_) => again_or(io::Error::last_os_error())?,
            }
        }
        Ok(())
    }

    /// **The one wait of every read and write**: a `poll` for the socket to be ready for
    /// `events` — without a bound when no deadline is given, otherwise on the link's clock, up to
    /// what is left of `deadline`. A deadline already reached is [`io::ErrorKind::TimedOut`]
    /// without a wait, whatever is there to read; readiness that is the peer's end, or an error,
    /// is answered by the read or write that follows.
    fn ready_by(
        &self,
        _worker: &WorkerCtx,
        events: libc::c_short,
        deadline: Option<Instant>,
    ) -> io::Result<()> {
        let descriptor = self.stream.as_raw_fd();
        loop {
            let mut failed = None;
            let mut poll = |milliseconds: libc::c_int| {
                let mut waiting = libc::pollfd {
                    fd: descriptor,
                    events,
                    revents: 0,
                };
                // SAFETY: one descriptor, the link's, open for the whole call.
                let answered = unsafe { libc::poll(&raw mut waiting, 1, milliseconds) };
                if answered < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() != io::ErrorKind::Interrupted {
                        failed = Some(error);
                    }
                }
                answered > 0
            };
            let ready = match deadline {
                None => poll(-1),
                Some(deadline) => {
                    let left = deadline.saturating_duration_since(self.clock.now());
                    if left.is_zero() {
                        return Err(out_of_time());
                    }
                    self.clock.wait(left, &mut |bound| {
                        poll(
                            libc::c_int::try_from(bound.as_micros().div_ceil(1000))
                                .unwrap_or(libc::c_int::MAX),
                        )
                    })
                }
            };
            if let Some(error) = failed {
                return Err(error);
            }
            if ready {
                return Ok(());
            }
        }
    }

    /// **End the link from this end**: a receive waiting anywhere returns, every later send and
    /// receive fails, and the peer hears the end.
    ///
    /// The two halves are shut one at a time, writing first: Darwin refuses `SHUT_RDWR` with
    /// `ENOTCONN` on a socket whose peer has shut its own writing half, and shuts neither half
    /// then — the peer, still reading, would never hear the end.
    pub fn close(&self, _worker: &WorkerCtx) {
        let _ = self.stream.shutdown(Shutdown::Write);
        let _ = self.stream.shutdown(Shutdown::Read);
    }

    /// **Stop writing and go on reading**: the connection's writing half shut, as a peer that has
    /// stopped talking may — a test's way to be one.
    #[cfg(any(test, feature = "trust-harness"))]
    pub fn stop_sending(&self, _worker: &WorkerCtx) {
        let _ = self.stream.shutdown(Shutdown::Write);
    }

    /// Raw bytes as one frame, past every bound — a test's way to send what no product sender can.
    #[cfg(test)]
    pub(crate) fn send_unframed(&self, worker: &WorkerCtx, bytes: &[u8]) -> io::Result<()> {
        self.send_bytes(worker, bytes)
    }
}

/// `Ok` for a read or write the socket did not take now (it is non-blocking) or a signal broke
/// off — the caller waits again — and the error itself otherwise.
fn again_or(error: io::Error) -> io::Result<()> {
    if matches!(
        error.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
    ) {
        Ok(())
    } else {
        Err(error)
    }
}

/// The error a link that ends inside a frame answers.
fn ended_inside_a_frame() -> io::Error {
    io::Error::new(
        io::ErrorKind::UnexpectedEof,
        "the tool link ended inside a frame",
    )
}

pub use server::{ToolPipe, ToolPipeName};

/// **The server half**: the running Folio's (`bt_app::tool_wire`, 0.5.0 T-05-MCP-PANE-TOOLS). Its
/// name — the socket's path under the data directory — is minted first, with no wait
/// ([`ToolPipeName::mint`]), so the panes born before the listener is bound are already told it;
/// the socket is then bound and listened on by a worker ([`ToolPipe::start_named`]). A client that
/// connects in between finds nothing bound — `folio mcp` answers that one request "Folio is not
/// running" and connects again at the next.
mod server {
    use std::{
        io,
        os::unix::{
            fs::PermissionsExt,
            io::{AsRawFd, RawFd},
            net::{UnixListener, UnixStream},
        },
        path::PathBuf,
        thread::JoinHandle,
    };
    #[cfg(any(test, feature = "trust-harness"))]
    use std::{sync::mpsc, time::Duration};

    use super::ToolLink;
    use crate::admission::WorkerCtx;

    /// **Folio's tool endpoint**, closed by `ToolPipe::retire_within` (tests only).
    #[must_use = "an endpoint is retired through `ToolPipe::retire_within`, never by its drop"]
    pub struct ToolPipe {
        name: String,
        #[cfg(any(test, feature = "trust-harness"))]
        path: PathBuf,
        /// The write end of the self-pipe the listener also waits on.
        stop: RawFd,
        listener: Option<JoinHandle<()>>,
        /// Hung up when the listener leaves: `retire_within`'s wait (tests only — the
        /// product's endpoint lives in a `static` for the process's life, as its two siblings do).
        #[cfg(any(test, feature = "trust-harness"))]
        ended: mpsc::Receiver<()>,
    }

    // SAFETY: `ended` is received on only by `retire_within`, which takes the value by `self`;
    // `stop` is a raw descriptor written only there and in the drop. Written out because a
    // process-wide endpoint lives in a `static`.
    unsafe impl Sync for ToolPipe {}

    /// **The tool endpoint's name, minted before it listens** — `FOLIO_TOOL_PIPE`'s value: the
    /// socket's path in the private runtime directory, computed from the data directory alone.
    #[derive(Clone, Debug, Eq, PartialEq)]
    pub struct ToolPipeName {
        name: String,
        path: PathBuf,
    }

    impl ToolPipeName {
        /// **The endpoint's name for the data directory `claim` holds**: the socket under the
        /// private runtime directory, named by the tag the claim was taken under — so naming it
        /// asks the file system nothing (no canonicalization: the claim did that when it was
        /// taken).
        ///
        /// # Errors
        ///
        /// A path that does not fit `sun_path` or is not text.
        pub fn of_claim(claim: &crate::instance::DataDirectoryClaim) -> io::Result<Self> {
            Self::at(crate::instance::tool_socket_path_in(
                &crate::instance::runtime_directory(),
                claim.tag(),
            ))
        }

        /// **The endpoint's name for `directory`**, for a test that holds no claim: its tag is
        /// resolved here.
        ///
        /// # Errors
        ///
        /// As [`Self::of_claim`].
        #[cfg(any(test, feature = "trust-harness"))]
        pub fn mint(directory: &std::path::Path) -> io::Result<Self> {
            Self::at(crate::instance::tool_socket_path(directory))
        }

        /// The name a socket path gives.
        fn at(path: PathBuf) -> io::Result<Self> {
            if !crate::instance::fits_a_socket_path(&path) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the tool endpoint's path does not fit sun_path",
                ));
            }
            let Some(name) = path.to_str().map(str::to_owned) else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the tool endpoint's path is not text",
                ));
            };
            Ok(Self { name, path })
        }

        /// The name, as a pane's environment is told it.
        #[must_use]
        pub fn as_str(&self) -> &str {
            &self.name
        }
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
            directory: &std::path::Path,
            on_link: impl FnMut(ToolLink) + Send + 'static,
        ) -> io::Result<Self> {
            Self::start_named(worker, ToolPipeName::mint(directory)?, on_link)
        }

        /// **Open the tool endpoint under `name` and start listening**: bound and listening
        /// before this returns, mode `0600` inside the `0700` runtime directory. Each client
        /// running as this user is handed to `on_link` on the listener's thread, which must not
        /// wait on it.
        ///
        /// # Errors
        ///
        /// A name already bound (a live Folio, or a stale file the claim had not cleared), or the
        /// kernel's refusal.
        pub fn start_named(
            _worker: &WorkerCtx,
            name: ToolPipeName,
            on_link: impl FnMut(ToolLink) + Send + 'static,
        ) -> io::Result<Self> {
            let ToolPipeName { name, path } = name;
            crate::instance::prepare_runtime_directory()?;
            let listener = UnixListener::bind(&path)?;
            // Set, not left to the umask: a process started under `umask 0` would otherwise stand
            // up a door anyone could open; the `0700` directory is the first lock and this the
            // second.
            if let Err(error) =
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
            {
                let _ = std::fs::remove_file(&path);
                return Err(error);
            }
            #[cfg(any(test, feature = "trust-harness"))]
            let (alive, ended) = mpsc::channel::<()>();
            let (wake, stop) = match crate::launch_pipe::self_pipe() {
                Ok(pair) => pair,
                Err(error) => {
                    let _ = std::fs::remove_file(&path);
                    return Err(error);
                }
            };
            let listener = crate::spawn_at_priority(
                "folio-tool-endpoint",
                crate::ThreadPriority::Normal,
                move |ctx| {
                    #[cfg(any(test, feature = "trust-harness"))]
                    let _alive = alive;
                    listen(ctx, &listener, wake, on_link);
                },
            );
            match listener {
                Ok(listener) => Ok(Self {
                    name,
                    #[cfg(any(test, feature = "trust-harness"))]
                    path,
                    stop,
                    listener: Some(listener),
                    #[cfg(any(test, feature = "trust-harness"))]
                    ended,
                }),
                Err(error) => {
                    // SAFETY: nothing else ever had either descriptor.
                    unsafe {
                        libc::close(wake);
                        libc::close(stop);
                    }
                    let _ = std::fs::remove_file(&path);
                    Err(error)
                }
            }
        }

        /// The path this endpoint listens on — `FOLIO_TOOL_PIPE`'s value.
        #[must_use]
        pub fn name(&self) -> &str {
            &self.name
        }

        /// **The door: stop listening, wait — up to `bound` — for the listener to leave, and take
        /// the name down.** Answers whether it left in time. Tests only: Folio's endpoint lives
        /// for the process's life, as its two siblings do.
        #[cfg(any(test, feature = "trust-harness"))]
        pub fn retire_within(mut self, _worker: &WorkerCtx, bound: Duration) -> bool {
            let word = [1u8];
            // SAFETY: the write end is this value's own descriptor, written and closed once: the
            // listener is taken below, so the drop finds none and leaves it alone.
            unsafe {
                libc::write(self.stop, word.as_ptr().cast(), 1);
                libc::close(self.stop);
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
            let _ = std::fs::remove_file(&self.path);
            left
        }
    }

    impl Drop for ToolPipe {
        /// Waits for nothing: hangs up the stop pipe, lets the listener go, and says so once. The
        /// name stays until the data directory's next claim unlinks it, as a Folio that died
        /// leaves it.
        fn drop(&mut self) {
            if let Some(listener) = self.listener.take() {
                let word = [1u8];
                // SAFETY: the write end is this value's own descriptor; the door took the
                // listener when it wrote and closed it, so this road is the only other one.
                unsafe {
                    libc::write(self.stop, word.as_ptr().cast(), 1);
                    libc::close(self.stop);
                }
                drop(listener);
                crate::door_skipped::say(
                    "the tool endpoint (`ToolPipe`)",
                    "its retire door",
                    "its listener was told to stop and let go of, and its name is the next \
                     claim's to unlink",
                );
            }
        }
    }

    /// Whether the peer runs as this user.
    fn peer_is_this_user(stream: &UnixStream) -> bool {
        // SAFETY: `geteuid` reads this process's own credentials and cannot fail.
        let mine = unsafe { libc::geteuid() };
        crate::peer::credentials(stream).is_ok_and(|peer| peer.uid == mine)
    }

    /// **The listener**: every connection of this user handed over, until the stop pipe speaks.
    fn listen(
        _worker: &WorkerCtx,
        listener: &UnixListener,
        wake: RawFd,
        mut on_link: impl FnMut(ToolLink),
    ) {
        loop {
            let mut waiting = [
                libc::pollfd {
                    fd: listener.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: wake,
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            // SAFETY: both descriptors are open for the whole call.
            let ready = unsafe { libc::poll(waiting.as_mut_ptr(), 2, -1) };
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                break;
            }
            if waiting[1].revents != 0 {
                break;
            }
            if waiting[0].revents & libc::POLLIN == 0 {
                continue;
            }
            match listener.accept() {
                Ok((stream, _)) => {
                    if !peer_is_this_user(&stream) {
                        continue;
                    }
                    if let Ok(link) =
                        ToolLink::over(stream, std::sync::Arc::new(crate::launch_clock::RealClock))
                    {
                        on_link(link);
                    }
                }
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) => {}
                Err(_) => break,
            }
        }
        // SAFETY: the read end is this thread's, closed once on its way out.
        unsafe {
            libc::close(wake);
        }
    }
}

#[cfg(test)]
#[path = "tool_pipe_tests.rs"]
mod tests;
