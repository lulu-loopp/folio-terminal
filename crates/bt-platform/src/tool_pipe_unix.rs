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
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::UnixStream,
    path::Path,
    sync::{Mutex, PoisonError},
    time::Duration,
};

use crate::admission::WorkerCtx;

use crate::tool_frame::{
    MAX_TOOL_FRAME_BYTES, MAX_TOOL_FRAME_HEAD_BYTES, ToolFrame, ToolFrameKind, ToolHeard,
    ToolLinkFault, encode_tool_frame, heard_of,
};

/// **How long a client waits for its hello to be answered** — the Windows arm's number and reason.
pub const HELLO_WITHIN: Duration = Duration::from_secs(5);

/// **How long one frame may take to be written** — the Windows arm's number and reason.
pub const SEND_WITHIN: Duration = Duration::from_secs(10);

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

/// **One end of a tool connection** — the Windows arm's contract: any number of senders, one
/// receiver at a time, [`close`](Self::close) from any thread.
pub struct ToolLink {
    stream: UnixStream,
    sending: Mutex<()>,
    receiving: Mutex<()>,
}

impl ToolLink {
    fn over(stream: UnixStream) -> io::Result<Self> {
        stream.set_write_timeout(Some(SEND_WITHIN))?;
        Ok(Self {
            stream,
            sending: Mutex::new(()),
            receiving: Mutex::new(()),
        })
    }

    /// **Connect to the endpoint at `endpoint`, prove it is a Folio of this user, then say
    /// `hello`** and wait [`HELLO_WITHIN`] for its answer.
    ///
    /// # Errors
    ///
    /// The Windows arm's list: [`ToolLinkFault::NotAnEndpoint`] before anything is opened;
    /// [`ToolLinkFault::Absent`] when no socket is there or nothing listens on it (Folio is not
    /// running); [`ToolLinkFault::NotFolio`] for an endpoint file or a peer that fails the checks,
    /// **with nothing written**; [`ToolLinkFault::Refused`]; [`ToolLinkFault::NoAnswer`];
    /// [`ToolLinkFault::Failed`].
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
        let stream = match UnixStream::connect(path) {
            Ok(stream) => stream,
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::ConnectionRefused | io::ErrorKind::NotFound
                ) =>
            {
                return Err(ToolLinkFault::Absent);
            }
            Err(error) => return Err(ToolLinkFault::Failed(error)),
        };
        let link = Self::over(stream).map_err(ToolLinkFault::Failed)?;
        // **Who answered, before a byte is written** — on Darwin the peer's pid is answered only
        // while the connection stands, which is now.
        if vet(&link).is_err() {
            return Err(ToolLinkFault::NotFolio);
        }
        link.send(worker, &ToolFrame::new(ToolFrameKind::Hello, 0, hello))
            .map_err(ToolLinkFault::Failed)?;
        match link.receive_within(worker, Some(HELLO_WITHIN)) {
            Ok(ToolHeard::Frame(frame)) if frame.kind == ToolFrameKind::Welcome => Ok(link),
            Ok(ToolHeard::Frame(frame)) if frame.kind == ToolFrameKind::Refused => Err(
                ToolLinkFault::Refused(String::from_utf8_lossy(&frame.body).into_owned()),
            ),
            _ => Err(ToolLinkFault::NoAnswer),
        }
    }

    /// **One frame out**, length first, within [`SEND_WITHIN`].
    ///
    /// # Errors
    ///
    /// A frame past [`MAX_TOOL_FRAME_BYTES`] (nothing written), a closed link, a peer that did not
    /// take it in time, or the socket's own error.
    pub fn send(&self, worker: &WorkerCtx, frame: &ToolFrame) -> io::Result<()> {
        self.send_bytes(worker, &encode_tool_frame(frame)?)
    }

    fn send_bytes(&self, _worker: &WorkerCtx, bytes: &[u8]) -> io::Result<()> {
        let Ok(length) = u32::try_from(bytes.len()) else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a frame longer than the tool endpoint's bound",
            ));
        };
        let _turn = self.sending.lock().unwrap_or_else(PoisonError::into_inner);
        let mut stream = &self.stream;
        stream.write_all(&length.to_be_bytes())?;
        stream.write_all(bytes)?;
        stream.flush()
    }

    /// **The next frame in**, waiting as long as it takes — or until [`Self::close`].
    ///
    /// # Errors
    ///
    /// The connection's end, or the socket's own error; every error is the end.
    pub fn receive(&self, worker: &WorkerCtx) -> io::Result<ToolHeard> {
        self.receive_within(worker, None)
    }

    fn receive_within(
        &self,
        _worker: &WorkerCtx,
        within: Option<Duration>,
    ) -> io::Result<ToolHeard> {
        let _turn = self
            .receiving
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Only a bounded wait touches the socket's read timeout. Darwin refuses the option
        // (`EINVAL`) on a socket whose peer has closed, while a read there still returns every
        // byte the peer wrote before it closed and then the end: so an unbounded read never sets
        // it, a bound the kernel refuses is a peer that can no longer keep the read waiting, and a
        // reset it refuses leaves the option on a link whose next read is its end.
        let bounded = within.is_some() && self.stream.set_read_timeout(within).is_ok();
        let heard = self.read_frame();
        if bounded {
            let _ = self.stream.set_read_timeout(None);
        }
        heard.map_err(|error| {
            if error.kind() == io::ErrorKind::WouldBlock {
                io::Error::new(
                    io::ErrorKind::TimedOut,
                    "the tool endpoint's peer said nothing in time",
                )
            } else {
                error
            }
        })
    }

    fn read_frame(&self) -> io::Result<ToolHeard> {
        let mut stream = &self.stream;
        let mut length = [0u8; 4];
        stream.read_exact(&mut length)?;
        let length = u32::from_be_bytes(length) as usize;
        if length <= MAX_TOOL_FRAME_BYTES {
            let mut bytes = vec![0u8; length];
            stream.read_exact(&mut bytes)?;
            return Ok(heard_of(bytes, false));
        }
        let mut head = vec![0u8; MAX_TOOL_FRAME_HEAD_BYTES];
        stream.read_exact(&mut head)?;
        let rest = (length - MAX_TOOL_FRAME_HEAD_BYTES) as u64;
        let thrown = io::copy(&mut stream.take(rest), &mut io::sink())?;
        if thrown != rest {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the tool link ended inside a frame",
            ));
        }
        Ok(heard_of(head, true))
    }

    /// **End the link from this end**: a receive waiting anywhere returns, every later send and
    /// receive fails, and the peer hears the end.
    pub fn close(&self, _worker: &WorkerCtx) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }

    /// Raw bytes as one frame, past every bound — a test's way to send what no product sender can.
    #[cfg(test)]
    pub(crate) fn send_unframed(&self, worker: &WorkerCtx, bytes: &[u8]) -> io::Result<()> {
        self.send_bytes(worker, bytes)
    }
}

#[cfg(any(test, feature = "trust-harness"))]
pub use server::ToolPipe;

/// **The server half**, built for tests alone until ticket 24 (T-05-MCP-PANE-TOOLS) brings the
/// running Folio's caller, its `# completions` row and the counted-only row of its drop.
#[cfg(any(test, feature = "trust-harness"))]
mod server {
    use std::{
        io,
        os::unix::{
            fs::PermissionsExt,
            io::{AsRawFd, RawFd},
            net::{UnixListener, UnixStream},
        },
        path::{Path, PathBuf},
        sync::mpsc,
        thread::JoinHandle,
        time::Duration,
    };

    use super::ToolLink;
    use crate::admission::WorkerCtx;

    /// **Folio's tool endpoint**, closed by [`ToolPipe::retire_within`].
    #[must_use = "an endpoint is retired through `ToolPipe::retire_within`, never by its drop"]
    pub struct ToolPipe {
        name: String,
        path: PathBuf,
        /// The write end of the self-pipe the listener also waits on.
        stop: RawFd,
        listener: Option<JoinHandle<()>>,
        ended: mpsc::Receiver<()>,
    }

    // SAFETY: `ended` is received on only by `retire_within`, which takes the value by `self`;
    // `stop` is a raw descriptor written only there and in the drop. Written out because a
    // process-wide endpoint lives in a `static`.
    unsafe impl Sync for ToolPipe {}

    impl ToolPipe {
        /// **Open the tool endpoint for `directory` and start listening**: bound and listening
        /// before this returns, mode `0600` inside the `0700` runtime directory. Each client
        /// running as this user is handed to `on_link` on the listener's thread, which must not
        /// wait on it.
        ///
        /// # Errors
        ///
        /// A path that does not fit `sun_path` or is not text, a name already bound (a live Folio,
        /// or a stale file the claim had not cleared), or the kernel's refusal.
        pub fn start(
            _worker: &WorkerCtx,
            directory: &Path,
            on_link: impl FnMut(ToolLink) + Send + 'static,
        ) -> io::Result<Self> {
            let path = crate::instance::tool_socket_path(directory);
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
                    let _alive = alive;
                    listen(ctx, &listener, wake, on_link);
                },
            );
            match listener {
                Ok(listener) => Ok(Self {
                    name,
                    path,
                    stop,
                    listener: Some(listener),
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
        /// the name down.** Answers whether it left in time.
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
                    if let Ok(link) = ToolLink::over(stream) {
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
