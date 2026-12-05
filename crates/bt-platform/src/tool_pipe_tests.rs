//! **The tool endpoint, both halves against each other** (MCN §11, "the endpoint" and "the wire"),
//! on whichever real arm this target compiles: hello and welcome, calls in flight answered out of
//! order, a cancel, a changed list, the end of a connection heard once, a refused hello, a name that
//! is no endpoint's refused before any open, nothing listening, a peer that fails the check never
//! told the credential, and a frame past the bound answered by its id with the link alive.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use super::*;
use crate::admission::WorkerCtx;
use crate::tool_frame::{MAX_TOOL_FRAME_BYTES, ToolFrame, ToolFrameKind, ToolHeard, ToolLinkFault};

/// A fresh data directory for the Unix arm's socket name; the pipe arm names none.
fn directory(tag: &str) -> std::path::PathBuf {
    let directory = bt_testpath::temp_path(&format!("bt-platform-tool-{tag}"));
    std::fs::create_dir_all(&directory).expect("the scratch directory is made");
    directory
}

/// **A thread of the thread door's**, so its body holds the worker's context every wait here
/// takes.
fn worker<T: Send + 'static>(
    body: impl FnOnce(&WorkerCtx) -> T + Send + 'static,
) -> std::thread::JoinHandle<T> {
    crate::spawn_at_priority("tool-pipe-test", crate::ThreadPriority::Normal, body)
        .expect("the test's worker starts")
}

/// `body` on a worker, its panic the test's.
fn on_a_worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> T {
    worker(body).join().expect("the test's worker")
}

/// **An endpoint whose every link is handed to the test**, each on a thread of its own.
fn endpoint(ctx: &WorkerCtx, tag: &str) -> (ToolPipe, Receiver<Arc<ToolLink>>) {
    let (to_test, links) = channel::<Arc<ToolLink>>();
    let to_test = Mutex::new(to_test);
    let pipe = ToolPipe::start(ctx, &directory(tag), move |link| {
        let _ = to_test.lock().expect("the hand-off").send(Arc::new(link));
    })
    .expect("the tool endpoint opens");
    (pipe, links)
}

/// **The server's reader**: every heard thing forwarded, and the end said once.
fn read_all(link: Arc<ToolLink>) -> Receiver<Option<ToolHeard>> {
    let (heard, from_link): (Sender<Option<ToolHeard>>, _) = channel();
    worker(move |ctx| {
        loop {
            match link.receive(ctx) {
                Ok(frame) => {
                    if heard.send(Some(frame)).is_err() {
                        return;
                    }
                }
                Err(_) => {
                    let _ = heard.send(None);
                    return;
                }
            }
        }
    });
    from_link
}

fn frame(heard: Option<ToolHeard>) -> ToolFrame {
    match heard {
        Some(ToolHeard::Frame(frame)) => frame,
        other => panic!("a whole frame, not {other:?}"),
    }
}

/// Connect `name` with `hello`, the server answering the hello with `answer` on its own thread.
fn connect_answered(
    ctx: &WorkerCtx,
    name: &str,
    links: &Receiver<Arc<ToolLink>>,
    hello: &[u8],
    answer: ToolFrameKind,
) -> (
    Result<ToolLink, ToolLinkFault>,
    Arc<ToolLink>,
    Receiver<Option<ToolHeard>>,
) {
    let name = name.to_owned();
    let hello = hello.to_vec();
    let client = worker(move |ctx| ToolLink::connect(ctx, &name, &hello));
    let server = links.recv().expect("the server got the link");
    let heard = read_all(Arc::clone(&server));
    let said = frame(heard.recv().expect("the hello arrives"));
    assert_eq!(said.kind, ToolFrameKind::Hello);
    let body: &[u8] = if answer == ToolFrameKind::Refused {
        b"child_gone"
    } else {
        b""
    };
    server
        .send(ctx, &ToolFrame::new(answer, 0, body))
        .expect("the answer is written");
    (client.join().expect("the client returns"), server, heard)
}

/// **One connection, several calls in flight**: the hello carries its body to the server; three
/// calls answered last first each reach the client under their own request id; a cancel and a
/// changed list each arrive as what they are.
#[test]
fn calls_in_flight_are_answered_out_of_order_on_one_connection() {
    on_a_worker(|ctx| {
        let (pipe, links) = endpoint(ctx, "in-flight");
        let name = pipe.name().to_owned();
        let (client, server, heard) = connect_answered(
            ctx,
            &name,
            &links,
            b"{\"credential\":\"x\"}",
            ToolFrameKind::Welcome,
        );
        let client = Arc::new(client.expect("welcomed"));
        for request in 1..=3u64 {
            client
                .send(
                    ctx,
                    &ToolFrame::new(ToolFrameKind::Call, request, format!("{{\"n\":{request}}}")),
                )
                .expect("a call is written");
        }
        let calls: Vec<ToolFrame> = (0..3)
            .map(|_| frame(heard.recv().expect("a call arrives")))
            .collect();
        assert_eq!(
            calls.iter().map(|call| call.request).collect::<Vec<_>>(),
            [1, 2, 3]
        );
        for call in calls.iter().rev() {
            let mut body = b"answer to ".to_vec();
            body.extend_from_slice(&call.body);
            server
                .send(
                    ctx,
                    &ToolFrame::new(ToolFrameKind::Answered, call.request, body),
                )
                .expect("an answer is written");
        }
        for request in [3u64, 2, 1] {
            let answer = frame(Some(client.receive(ctx).expect("an answer arrives")));
            assert_eq!(answer.kind, ToolFrameKind::Answered);
            assert_eq!(answer.request, request);
            assert_eq!(
                answer.body,
                format!("answer to {{\"n\":{request}}}").into_bytes()
            );
        }
        client
            .send(ctx, &ToolFrame::new(ToolFrameKind::Cancel, 4, Vec::new()))
            .expect("a cancel is written");
        let cancel = frame(heard.recv().expect("the cancel arrives"));
        assert_eq!((cancel.kind, cancel.request), (ToolFrameKind::Cancel, 4));
        server
            .send(ctx, &ToolFrame::new(ToolFrameKind::Changed, 0, Vec::new()))
            .expect("a change is written");
        assert_eq!(
            frame(Some(client.receive(ctx).expect("the change arrives"))).kind,
            ToolFrameKind::Changed
        );
        client.close(ctx);
        drop(client);
        assert_eq!(
            heard.recv().expect("the end is heard"),
            None,
            "the connection's end is heard once"
        );
        server.close(ctx);
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// **A refused hello is the refusal, with Folio's word**, and no link.
#[test]
fn a_refused_hello_gives_no_link_and_says_why() {
    on_a_worker(|ctx| {
        let (pipe, links) = endpoint(ctx, "refused");
        let name = pipe.name().to_owned();
        let (client, server, _heard) =
            connect_answered(ctx, &name, &links, b"{}", ToolFrameKind::Refused);
        match client {
            Err(ToolLinkFault::Refused(word)) => assert_eq!(word, "child_gone"),
            other => panic!("refused, not {:?}", other.map(drop)),
        }
        server.close(ctx);
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// **A name no tool endpoint is ever given is refused before anything is opened.**
#[test]
fn a_name_that_is_not_a_tool_endpoints_is_refused_before_any_open() {
    on_a_worker(|ctx| {
        let (pipe, _links) = endpoint(ctx, "names");
        assert!(
            names_a_tool_pipe(pipe.name()),
            "{} is a tool endpoint's name",
            pipe.name()
        );
        for name in [
            "",
            "folio-tool-abc",
            r"\\.\pipe\folio-attention-0123-45-6789",
            r"\\server\pipe\folio-tool-0123",
            r"\\.\pipe\folio-tool-01\..\x",
            "relative/x.tool.sock",
            "/tmp/x.attn.sock",
            "/tmp/.tool.sock",
        ] {
            assert!(!names_a_tool_pipe(name), "{name:?} names no tool endpoint");
            assert!(
                matches!(
                    ToolLink::connect(ctx, name, b"credential"),
                    Err(ToolLinkFault::NotAnEndpoint)
                ),
                "{name:?} is refused before any open"
            );
        }
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// **Nothing listening is `Absent`** — Folio is not running — never a wait, never a guess.
#[test]
fn nothing_listening_is_absent() {
    on_a_worker(|ctx| {
        let (pipe, _links) = endpoint(ctx, "absent");
        let name = pipe.name().to_owned();
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
        assert!(matches!(
            ToolLink::connect(ctx, &name, b"credential"),
            Err(ToolLinkFault::Absent)
        ));
    });
}

/// **A peer that fails the check is told nothing**: the client asks who answered before it writes
/// the hello, so a server it refuses hears the connection end without a single frame.
///
/// The client refuses only once the server holds the link: a server takes a connection only from
/// a peer whose credentials it can still read, and on Darwin a peer that has closed has none
/// (`peer::credentials`), so a refusal before the accept would leave the server nothing to hear.
#[test]
fn a_peer_that_fails_the_check_never_hears_the_credential() {
    on_a_worker(|ctx| {
        let (pipe, links) = endpoint(ctx, "unvetted");
        let name = pipe.name().to_owned();
        let (accepted, held) = channel::<()>();
        let client = worker(move |ctx| {
            ToolLink::connect_vetted(ctx, &name, b"the credential", |_| {
                let _ = held.recv();
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "not a Folio",
                ))
            })
            .map(drop)
        });
        let server = links.recv().expect("the server got the link");
        let heard = read_all(Arc::clone(&server));
        accepted.send(()).expect("the client waits in its check");
        assert!(matches!(
            client.join().expect("the client returns"),
            Err(ToolLinkFault::NotFolio)
        ));
        assert_eq!(
            heard.recv().expect("the end is heard"),
            None,
            "the server heard the end and no frame: the credential was never written"
        );
        server.close(ctx);
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// **What a peer said before it closed is still heard, then the end** — Folio's last answer and
/// then its hang-up, read after both: the receiver reads what was written before the close.
///
/// MUTATION: set the socket's read timeout on every receive, bounded or not, and on Darwin the
/// kernel refuses the option once the peer has closed, so the read fails before the frame.
#[test]
fn a_frame_said_before_the_peer_closed_is_heard_before_the_end() {
    on_a_worker(|ctx| {
        let (pipe, links) = endpoint(ctx, "said-then-gone");
        let name = pipe.name().to_owned();
        let client = worker(move |ctx| ToolLink::connect(ctx, &name, b"{}"));
        let server = links.recv().expect("the server got the link");
        let hello = frame(Some(server.receive(ctx).expect("the hello arrives")));
        assert_eq!(hello.kind, ToolFrameKind::Hello);
        server
            .send(ctx, &ToolFrame::new(ToolFrameKind::Welcome, 0, Vec::new()))
            .expect("the welcome is written");
        let client = client
            .join()
            .expect("the client returns")
            .expect("welcomed");
        client
            .send(ctx, &ToolFrame::new(ToolFrameKind::Call, 7, b"{}".to_vec()))
            .expect("the last call is written");
        drop(client);
        let last = frame(Some(server.receive(ctx).expect("the last call is heard")));
        assert_eq!((last.kind, last.request), (ToolFrameKind::Call, 7));
        assert!(server.receive(ctx).is_err(), "then the end");
        server.close(ctx);
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// **A test's clock for the socket arm's deadlines**: each wait the link makes first has the
/// server say the next piece of its answer, then waits for the socket within the suite's patience —
/// the piece is already there — and moves the clock by [`DRIBBLE_STEP`], or by the whole bound
/// when less is left. Progress never stops; only the clock decides when the deadline comes.
#[cfg(unix)]
struct Dribbling {
    began: std::time::Instant,
    moved: Mutex<std::time::Duration>,
    /// The server's end, handed over once the listener has it.
    peer: Mutex<Receiver<std::os::unix::net::UnixStream>>,
    server: Mutex<Option<std::os::unix::net::UnixStream>>,
    pieces: Mutex<std::collections::VecDeque<Vec<u8>>>,
}

/// How far one of [`Dribbling`]'s waits moves its clock.
#[cfg(unix)]
const DRIBBLE_STEP: std::time::Duration = std::time::Duration::from_secs(2);

#[cfg(unix)]
impl crate::launch_clock::LaunchClock for Dribbling {
    fn now(&self) -> std::time::Instant {
        self.began + *self.moved.lock().expect("the clock")
    }

    fn wait(
        &self,
        bound: std::time::Duration,
        ready: &mut dyn FnMut(std::time::Duration) -> bool,
    ) -> bool {
        use std::io::Write;
        if let Some(piece) = self.pieces.lock().expect("the pieces").pop_front() {
            let mut server = self.server.lock().expect("the server's end");
            let server = server.get_or_insert_with(|| {
                self.peer
                    .lock()
                    .expect("the hand-over")
                    .recv()
                    .expect("the server's end arrives")
            });
            server.write_all(&piece).expect("the piece is said");
        }
        let acted = ready(crate::door_skipped::PATIENCE);
        *self.moved.lock().expect("the clock") += if acted {
            DRIBBLE_STEP.min(bound)
        } else {
            bound
        };
        acted
    }
}

/// RED (T-05-MCP-SERVER fix round, review finding 2) — **a hello answered piece by piece is
/// refused at its deadline, however steadily the pieces come.** The server says its welcome a
/// piece at a time — the length, then one byte — each piece when the client waits again, and each
/// wait moves the client's clock by two seconds. [`HELLO_WITHIN`] is five: the answer's third wait
/// has one second left and its fourth none, so the client gives up with the welcome unfinished. A
/// bound that started afresh at every read would wait out every piece and be welcomed.
///
/// MUTATION: read the deadline afresh for each wait (the clock's reading plus the bound, inside the
/// read) and the client is welcomed.
#[cfg(unix)]
#[test]
fn a_hello_answered_piece_by_piece_past_its_deadline_is_no_answer() {
    on_a_worker(|ctx| {
        let (pipe, links) = endpoint(ctx, "dribbled");
        let name = pipe.name().to_owned();
        let welcome = crate::tool_frame::encode_tool_frame(&ToolFrame::new(
            ToolFrameKind::Welcome,
            0,
            Vec::new(),
        ))
        .expect("within the bound");
        let length = u32::try_from(welcome.len()).expect("a short frame");
        let mut pieces = std::collections::VecDeque::new();
        pieces.push_back(length.to_be_bytes().to_vec());
        pieces.extend(welcome.iter().map(|byte| vec![*byte]));
        let (to_clock, peer) = channel();
        let clock = Arc::new(Dribbling {
            began: std::time::Instant::now(),
            moved: Mutex::new(std::time::Duration::ZERO),
            peer: Mutex::new(peer),
            server: Mutex::new(None),
            pieces: Mutex::new(pieces),
        });
        let on_clock: Arc<dyn crate::launch_clock::LaunchClock> = clock.clone();
        let client = worker(move |ctx| {
            ToolLink::connect_on(ctx, &name, b"{}", |_| Ok(()), on_clock).map(drop)
        });
        let server = links.recv().expect("the server got the link");
        to_clock
            .send(server.stream.try_clone().expect("the server's end"))
            .expect("the clock takes it");
        let answered = client.join().expect("the client returns");
        assert!(
            matches!(answered, Err(ToolLinkFault::NoAnswer)),
            "the hello is refused at its deadline: {answered:?}"
        );
        assert!(
            !clock.pieces.lock().expect("the pieces").is_empty(),
            "the welcome was still coming"
        );
        server.close(ctx);
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// **A listener that takes no connection**, bound at a tool endpoint's name as the server binds it
/// (`0600`, this user's) with a backlog of one, and connections made to it until the kernel takes
/// no more — what a client meets at a Folio too busy to accept. The listener and the connections
/// it holds are returned so they stand while the test runs.
#[cfg(unix)]
fn a_full_listener(tag: &str) -> (std::os::fd::OwnedFd, Vec<std::os::fd::OwnedFd>, String) {
    use std::os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{ffi::OsStrExt, fs::PermissionsExt},
    };
    /// A socket of the test's, its descriptor owned.
    fn socket() -> OwnedFd {
        // SAFETY: plain arguments; the descriptor is checked before it is owned.
        let descriptor = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
        assert!(
            descriptor >= 0,
            "a socket: {}",
            std::io::Error::last_os_error()
        );
        // SAFETY: just made, held by nothing else.
        unsafe { OwnedFd::from_raw_fd(descriptor) }
    }
    let path = crate::instance::tool_socket_path(&directory(tag));
    crate::instance::prepare_runtime_directory().expect("the runtime directory");
    let _ = std::fs::remove_file(&path);
    // SAFETY: an all-zero `sockaddr_un` is a valid, empty address.
    let mut address: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    address.sun_family = libc::AF_UNIX as libc::sa_family_t;
    let name = path.as_os_str().as_bytes();
    for (slot, byte) in address.sun_path.iter_mut().zip(name) {
        *slot = *byte as libc::c_char;
    }
    let length =
        (std::mem::offset_of!(libc::sockaddr_un, sun_path) + name.len() + 1) as libc::socklen_t;
    let listener = socket();
    // SAFETY: `address` is a live local and `length` is no longer than it.
    let bound = unsafe {
        libc::bind(
            listener.as_raw_fd(),
            (&raw const address).cast::<libc::sockaddr>(),
            length,
        )
    };
    assert_eq!(bound, 0, "bound: {}", std::io::Error::last_os_error());
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))
        .expect("the socket is this user's alone");
    // One, not none: Darwin reads a backlog of none as the system's largest.
    // SAFETY: a bound socket of the test's.
    assert_eq!(unsafe { libc::listen(listener.as_raw_fd(), 1) }, 0);
    let mut held = Vec::new();
    loop {
        let waiting = socket();
        // SAFETY: a socket of the test's; its flags read, and one added.
        unsafe {
            let flags = libc::fcntl(waiting.as_raw_fd(), libc::F_GETFL);
            assert_eq!(
                libc::fcntl(waiting.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK),
                0
            );
        }
        // SAFETY: as for the bind.
        let connected = unsafe {
            libc::connect(
                waiting.as_raw_fd(),
                (&raw const address).cast::<libc::sockaddr>(),
                length,
            )
        };
        if connected != 0 {
            let error = std::io::Error::last_os_error();
            assert!(
                matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::ConnectionRefused
                ),
                "the backlog is full, not {error:?}"
            );
            break;
        }
        held.push(waiting);
        assert!(held.len() <= 16, "a backlog of one fills within a few");
    }
    let name = path.to_str().expect("a text path").to_owned();
    (listener, held, name)
}

/// **A test's clock that is late from its second reading on**: the first reading starts the
/// connection's deadline; every later one finds only [`LEFT`] of it.
#[cfg(unix)]
struct Late {
    began: std::time::Instant,
    read: std::sync::atomic::AtomicBool,
}

/// What [`Late`] leaves of the hello's bound.
#[cfg(unix)]
const LEFT: std::time::Duration = std::time::Duration::from_millis(50);

#[cfg(unix)]
impl crate::launch_clock::LaunchClock for Late {
    fn now(&self) -> std::time::Instant {
        if self.read.swap(true, std::sync::atomic::Ordering::SeqCst) {
            self.began + (HELLO_WITHIN - LEFT)
        } else {
            self.began
        }
    }

    fn wait(
        &self,
        bound: std::time::Duration,
        ready: &mut dyn FnMut(std::time::Duration) -> bool,
    ) -> bool {
        ready(bound)
    }
}

/// RED (T-05-MCP-SERVER fix round 2, review finding 2) — **a connection the listener cannot take
/// comes back within the hello's bound.** The listener's backlog is full and it never accepts.
/// Linux keeps a blocking connect waiting for room: the client waits only for what is left of its
/// deadline — the clock leaves it 50 ms — and is answered that Folio did not answer. Darwin
/// refuses a full backlog at once, as it refuses a socket nothing listens on: `Absent`.
///
/// MUTATION (Linux): connect without the bound and the client waits for the listener for ever.
#[cfg(unix)]
#[test]
fn a_connection_the_listener_cannot_take_comes_back_within_the_bound() {
    on_a_worker(|ctx| {
        let (_listener, _held, name) = a_full_listener("full");
        let clock = Arc::new(Late {
            began: std::time::Instant::now(),
            read: std::sync::atomic::AtomicBool::new(false),
        });
        let answered = ToolLink::connect_on(ctx, &name, b"{}", |_| Ok(()), clock).map(drop);
        if cfg!(any(target_os = "linux", target_os = "android")) {
            assert!(
                matches!(answered, Err(ToolLinkFault::NoAnswer)),
                "the connect gives up at its deadline: {answered:?}"
            );
        } else {
            assert!(
                matches!(answered, Err(ToolLinkFault::Absent)),
                "the kernel refuses a full backlog: {answered:?}"
            );
        }
        let _ = std::fs::remove_file(&name);
    });
}

/// **A test's clock that moves only when told**: a test spends it, and each wait that finds the
/// socket not ready moves it by the whole bound the link asked for. Every bound asked for is kept.
#[cfg(unix)]
struct Spent {
    began: std::time::Instant,
    moved: Mutex<std::time::Duration>,
    bounds: Mutex<Vec<std::time::Duration>>,
}

#[cfg(unix)]
impl Spent {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            began: std::time::Instant::now(),
            moved: Mutex::new(std::time::Duration::ZERO),
            bounds: Mutex::new(Vec::new()),
        })
    }

    fn spend(&self, span: std::time::Duration) {
        *self.moved.lock().expect("the clock") += span;
    }
}

#[cfg(unix)]
impl crate::launch_clock::LaunchClock for Spent {
    fn now(&self) -> std::time::Instant {
        self.began + *self.moved.lock().expect("the clock")
    }

    fn wait(
        &self,
        bound: std::time::Duration,
        ready: &mut dyn FnMut(std::time::Duration) -> bool,
    ) -> bool {
        self.bounds.lock().expect("the bounds").push(bound);
        let acted = ready(std::time::Duration::ZERO);
        if !acted {
            self.spend(bound);
        }
        acted
    }
}

/// RED (T-05-MCP-SERVER fix round 3, review finding) — **a hello is not written once the
/// handshake has spent its allowance.** The check of who answered takes the whole of
/// [`HELLO_WITHIN`] on the client's clock (once the server holds the connection, so it hears the
/// end): the client gives up as not answered, and the server hears the connection end without a
/// byte of the hello.
///
/// MUTATION: write the hello under a frame's own fresh bound and the server hears it.
#[cfg(unix)]
#[test]
fn a_hello_is_not_written_once_the_handshake_has_spent_its_allowance() {
    on_a_worker(|ctx| {
        let (pipe, links) = endpoint(ctx, "spent");
        let name = pipe.name().to_owned();
        let clock = Spent::new();
        let spender = Arc::clone(&clock);
        let on_clock: Arc<dyn crate::launch_clock::LaunchClock> = clock;
        let (held, accepted) = channel::<()>();
        let client = worker(move |ctx| {
            ToolLink::connect_on(
                ctx,
                &name,
                b"credential",
                move |_| {
                    accepted.recv().expect("the server holds the connection");
                    spender.spend(HELLO_WITHIN);
                    Ok(())
                },
                on_clock,
            )
            .map(drop)
        });
        let server = links.recv().expect("the server got the link");
        held.send(()).expect("the client is told");
        let heard = read_all(Arc::clone(&server));
        let answered = client.join().expect("the client returns");
        assert!(
            matches!(answered, Err(ToolLinkFault::NoAnswer)),
            "the handshake ran out: {answered:?}"
        );
        assert!(
            heard.recv().expect("the server hears the end").is_none(),
            "no hello was written"
        );
        server.close(ctx);
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// RED (T-05-MCP-SERVER fix round 3, review finding) — **a hello the peer takes slowly has only
/// what is left of the handshake's allowance.** The check of who answered leaves one second of
/// [`HELLO_WITHIN`]; the hello is bigger than the socket holds and the server reads none of it.
/// Every wait the write makes asks for no more than that second, and the client gives up as not
/// answered when it is gone — not after a frame's own ten seconds.
///
/// MUTATION: write the hello under a frame's own fresh bound and its first wait asks for ten
/// seconds.
#[cfg(unix)]
#[test]
fn a_hello_the_peer_takes_slowly_has_only_what_is_left_of_the_allowance() {
    on_a_worker(|ctx| {
        let (pipe, links) = endpoint(ctx, "slow-hello");
        let name = pipe.name().to_owned();
        let clock = Spent::new();
        let spender = Arc::clone(&clock);
        let on_clock: Arc<dyn crate::launch_clock::LaunchClock> = clock.clone();
        let (held, accepted) = channel::<()>();
        let left = std::time::Duration::from_secs(1);
        let client = worker(move |ctx| {
            let hello = vec![b'x'; 3 * 1024 * 1024];
            ToolLink::connect_on(
                ctx,
                &name,
                &hello,
                move |_| {
                    accepted.recv().expect("the server holds the connection");
                    spender.spend(HELLO_WITHIN - left);
                    Ok(())
                },
                on_clock,
            )
            .map(drop)
        });
        let server = links.recv().expect("the server got the link");
        held.send(()).expect("the client is told");
        let answered = client.join().expect("the client returns");
        assert!(
            matches!(answered, Err(ToolLinkFault::NoAnswer)),
            "the handshake ran out: {answered:?}"
        );
        let bounds = clock.bounds.lock().expect("the bounds").clone();
        assert!(!bounds.is_empty(), "the hello waited for room");
        assert!(
            bounds.iter().all(|bound| *bound <= left),
            "each wait asked for no more than what was left: {bounds:?}"
        );
        server.close(ctx);
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// **A frame past the bound is answered by its head and the link goes on**: the receiver throws its
/// body away, hears whose it was, and reads the next frame whole.
#[test]
fn a_frame_past_the_bound_says_whose_it_was_and_the_link_goes_on() {
    on_a_worker(|ctx| {
        let (pipe, links) = endpoint(ctx, "oversize");
        let name = pipe.name().to_owned();
        let (client, server, heard) =
            connect_answered(ctx, &name, &links, b"{}", ToolFrameKind::Welcome);
        let client = client.expect("welcomed");
        let mut big = b"call 5\n".to_vec();
        big.resize(MAX_TOOL_FRAME_BYTES + 1024, b'x');
        assert!(
            client
                .send(
                    ctx,
                    &ToolFrame::new(ToolFrameKind::Call, 5, big[7..].to_vec())
                )
                .is_err(),
            "the product's sender refuses it whole"
        );
        client
            .send_unframed(ctx, &big)
            .expect("the raw bytes are written");
        client
            .send(ctx, &ToolFrame::new(ToolFrameKind::Call, 6, b"{}".to_vec()))
            .expect("the next call is written");
        assert_eq!(
            heard.recv().expect("the oversize is heard"),
            Some(ToolHeard::TooLong {
                kind: ToolFrameKind::Call,
                request: 5
            })
        );
        assert_eq!(
            frame(heard.recv().expect("the next call arrives")).request,
            6
        );
        client.close(ctx);
        server.close(ctx);
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
    });
}

/// **The Unix arm's endpoint file**: a socket of this user, mode `0600`, under the private runtime
/// directory; taken down by the retire door; and a name already bound is refused.
#[cfg(unix)]
#[test]
fn the_socket_is_this_users_alone_and_goes_with_its_endpoint() {
    on_a_worker(|ctx| {
        use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
        let place = directory("socket");
        let (to_test, _links) = channel::<ToolLink>();
        let to_test = Mutex::new(to_test);
        let pipe = ToolPipe::start(ctx, &place, move |link| {
            let _ = to_test.lock().expect("the hand-off").send(link);
        })
        .expect("the tool endpoint opens");
        let path = std::path::PathBuf::from(pipe.name());
        let metadata = std::fs::symlink_metadata(&path).expect("the socket is there");
        assert!(metadata.file_type().is_socket());
        // SAFETY: `geteuid` reads this process's own credentials and cannot fail.
        assert_eq!(metadata.uid(), unsafe { libc::geteuid() });
        assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
        assert!(
            ToolPipe::start(ctx, &place, |_| {}).is_err(),
            "a name already bound is refused, never taken over"
        );
        assert!(pipe.retire_within(ctx, crate::door_skipped::PATIENCE));
        assert!(
            std::fs::symlink_metadata(&path).is_err(),
            "the retire door takes the name down"
        );
    });
}

/// RED (T-05-MCP-SERVER, ruling (a) 2026-12-05) — **an endpoint dropped without its door waits for
/// nothing, and says so once.**
///
/// A client connects and the listener is held inside `on_link` for the whole of the drop: a drop
/// that joined the listener would stand until the test let go, and the test lets go only after the
/// drop has answered.
///
/// MUTATION: join the listener in `Drop` and the drop's thread does not answer within the suite's
/// patience; take the saying out and the count is zero.
#[test]
fn an_endpoint_dropped_without_its_door_waits_for_nothing_and_says_so_once() {
    let (release, held) = channel::<()>();
    let (entered, inside) = channel::<()>();
    let held = Mutex::new(held);
    let (pipe, name) = on_a_worker(move |ctx| {
        let pipe = ToolPipe::start(ctx, &directory("dropped"), move |_link| {
            let _ = entered.send(());
            let _ = held.lock().expect("the hold").recv();
        })
        .expect("the tool endpoint opens");
        let name = pipe.name().to_owned();
        (pipe, name)
    });
    let client = worker(move |ctx| ToolLink::connect(ctx, &name, b"{}").map(drop));
    inside.recv().expect("the listener is inside `on_link`");
    let skipped = crate::door_skipped::dropped_alone(pipe, "a drop while the listener is held");
    assert_eq!(skipped, 1, "the drop says its skipped door once");
    let _ = release.send(());
    // The listener let go of the link unanswered: the client's hello is not welcomed.
    assert!(client.join().expect("the client returns").is_err());
}
