//! **The tool endpoint, both halves against each other** (MCN §11, "the endpoint" and "the wire"),
//! on whichever real arm this target compiles: hello and welcome, calls in flight answered out of
//! order, a cancel, a changed list, the end of a connection heard once, a refused hello, a name that
//! is no endpoint's refused before any open, nothing listening, a peer that fails the check never
//! told the credential, and a frame past the bound answered by its id with the link alive.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::tool_frame::{MAX_TOOL_FRAME_BYTES, ToolFrame, ToolFrameKind, ToolHeard, ToolLinkFault};

/// How long a test waits for something it expects; nothing here takes more than milliseconds.
const PATIENCE: Duration = Duration::from_secs(10);

/// A fresh data directory for the Unix arm's socket name; the pipe arm names none.
fn directory(tag: &str) -> std::path::PathBuf {
    let directory = bt_testpath::temp_path(&format!("bt-platform-tool-{tag}"));
    std::fs::create_dir_all(&directory).expect("the scratch directory is made");
    directory
}

/// **An endpoint whose every link is handed to the test**, each on a thread of its own.
fn endpoint(tag: &str) -> (ToolPipe, Receiver<Arc<ToolLink>>) {
    let (to_test, links) = channel::<Arc<ToolLink>>();
    let to_test = Mutex::new(to_test);
    let pipe = ToolPipe::start(&directory(tag), move |link| {
        let _ = to_test.lock().expect("the hand-off").send(Arc::new(link));
    })
    .expect("the tool endpoint opens");
    (pipe, links)
}

/// **The server's reader**: every heard thing forwarded, and the end said once.
fn read_all(link: Arc<ToolLink>) -> Receiver<Option<ToolHeard>> {
    let (heard, from_link): (Sender<Option<ToolHeard>>, _) = channel();
    std::thread::spawn(move || {
        loop {
            match link.receive() {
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
    let client = std::thread::spawn(move || ToolLink::connect(&name, &hello));
    let server = links
        .recv_timeout(PATIENCE)
        .expect("the server got the link");
    let heard = read_all(Arc::clone(&server));
    let said = frame(heard.recv_timeout(PATIENCE).expect("the hello arrives"));
    assert_eq!(said.kind, ToolFrameKind::Hello);
    let body: &[u8] = if answer == ToolFrameKind::Refused {
        b"child_gone"
    } else {
        b""
    };
    server
        .send(&ToolFrame::new(answer, 0, body))
        .expect("the answer is written");
    (client.join().expect("the client returns"), server, heard)
}

/// **One connection, several calls in flight**: the hello carries its body to the server; three
/// calls answered last first each reach the client under their own request id; a cancel and a
/// changed list each arrive as what they are.
#[test]
fn calls_in_flight_are_answered_out_of_order_on_one_connection() {
    let (pipe, links) = endpoint("in-flight");
    let name = pipe.name().to_owned();
    let (client, server, heard) = connect_answered(
        &name,
        &links,
        b"{\"credential\":\"x\"}",
        ToolFrameKind::Welcome,
    );
    let client = Arc::new(client.expect("welcomed"));
    for request in 1..=3u64 {
        client
            .send(&ToolFrame::new(
                ToolFrameKind::Call,
                request,
                format!("{{\"n\":{request}}}"),
            ))
            .expect("a call is written");
    }
    let calls: Vec<ToolFrame> = (0..3)
        .map(|_| frame(heard.recv_timeout(PATIENCE).expect("a call arrives")))
        .collect();
    assert_eq!(
        calls.iter().map(|call| call.request).collect::<Vec<_>>(),
        [1, 2, 3]
    );
    for call in calls.iter().rev() {
        let mut body = b"answer to ".to_vec();
        body.extend_from_slice(&call.body);
        server
            .send(&ToolFrame::new(ToolFrameKind::Answered, call.request, body))
            .expect("an answer is written");
    }
    for request in [3u64, 2, 1] {
        let answer = frame(Some(client.receive().expect("an answer arrives")));
        assert_eq!(answer.kind, ToolFrameKind::Answered);
        assert_eq!(answer.request, request);
        assert_eq!(
            answer.body,
            format!("answer to {{\"n\":{request}}}").into_bytes()
        );
    }
    client
        .send(&ToolFrame::new(ToolFrameKind::Cancel, 4, Vec::new()))
        .expect("a cancel is written");
    let cancel = frame(heard.recv_timeout(PATIENCE).expect("the cancel arrives"));
    assert_eq!((cancel.kind, cancel.request), (ToolFrameKind::Cancel, 4));
    server
        .send(&ToolFrame::new(ToolFrameKind::Changed, 0, Vec::new()))
        .expect("a change is written");
    assert_eq!(
        frame(Some(client.receive().expect("the change arrives"))).kind,
        ToolFrameKind::Changed
    );
    client.close();
    drop(client);
    assert_eq!(
        heard.recv_timeout(PATIENCE).expect("the end is heard"),
        None,
        "the connection's end is heard once"
    );
    server.close();
    assert!(pipe.retire_within(PATIENCE));
}

/// **A refused hello is the refusal, with Folio's word**, and no link.
#[test]
fn a_refused_hello_gives_no_link_and_says_why() {
    let (pipe, links) = endpoint("refused");
    let name = pipe.name().to_owned();
    let (client, server, _heard) = connect_answered(&name, &links, b"{}", ToolFrameKind::Refused);
    match client {
        Err(ToolLinkFault::Refused(word)) => assert_eq!(word, "child_gone"),
        other => panic!("refused, not {:?}", other.map(drop)),
    }
    server.close();
    assert!(pipe.retire_within(PATIENCE));
}

/// **A name no tool endpoint is ever given is refused before anything is opened.**
#[test]
fn a_name_that_is_not_a_tool_endpoints_is_refused_before_any_open() {
    let (pipe, _links) = endpoint("names");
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
                ToolLink::connect(name, b"credential"),
                Err(ToolLinkFault::NotAnEndpoint)
            ),
            "{name:?} is refused before any open"
        );
    }
    assert!(pipe.retire_within(PATIENCE));
}

/// **Nothing listening is `Absent`** — Folio is not running — never a wait, never a guess.
#[test]
fn nothing_listening_is_absent() {
    let (pipe, _links) = endpoint("absent");
    let name = pipe.name().to_owned();
    assert!(pipe.retire_within(PATIENCE));
    assert!(matches!(
        ToolLink::connect(&name, b"credential"),
        Err(ToolLinkFault::Absent)
    ));
}

/// **A peer that fails the check is told nothing**: the client asks who answered before it writes
/// the hello, so a server it refuses hears the connection end without a single frame.
#[test]
fn a_peer_that_fails_the_check_never_hears_the_credential() {
    let (pipe, links) = endpoint("unvetted");
    let name = pipe.name().to_owned();
    let client = std::thread::spawn(move || {
        ToolLink::connect_vetted(&name, b"the credential", |_| {
            Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "not a Folio",
            ))
        })
        .map(drop)
    });
    let server = links
        .recv_timeout(PATIENCE)
        .expect("the server got the link");
    let heard = read_all(Arc::clone(&server));
    assert!(matches!(
        client.join().expect("the client returns"),
        Err(ToolLinkFault::NotFolio)
    ));
    assert_eq!(
        heard.recv_timeout(PATIENCE).expect("the end is heard"),
        None,
        "the server heard the end and no frame: the credential was never written"
    );
    server.close();
    assert!(pipe.retire_within(PATIENCE));
}

/// **A frame past the bound is answered by its head and the link goes on**: the receiver throws its
/// body away, hears whose it was, and reads the next frame whole.
#[test]
fn a_frame_past_the_bound_says_whose_it_was_and_the_link_goes_on() {
    let (pipe, links) = endpoint("oversize");
    let name = pipe.name().to_owned();
    let (client, server, heard) = connect_answered(&name, &links, b"{}", ToolFrameKind::Welcome);
    let client = client.expect("welcomed");
    let mut big = b"call 5\n".to_vec();
    big.resize(MAX_TOOL_FRAME_BYTES + 1024, b'x');
    assert!(
        client
            .send(&ToolFrame::new(ToolFrameKind::Call, 5, big[7..].to_vec()))
            .is_err(),
        "the product's sender refuses it whole"
    );
    client
        .send_unframed(&big)
        .expect("the raw bytes are written");
    client
        .send(&ToolFrame::new(ToolFrameKind::Call, 6, b"{}".to_vec()))
        .expect("the next call is written");
    assert_eq!(
        heard.recv_timeout(PATIENCE).expect("the oversize is heard"),
        Some(ToolHeard::TooLong {
            kind: ToolFrameKind::Call,
            request: 5
        })
    );
    assert_eq!(
        frame(heard.recv_timeout(PATIENCE).expect("the next call arrives")).request,
        6
    );
    client.close();
    server.close();
    assert!(pipe.retire_within(PATIENCE));
}

/// **The Unix arm's endpoint file**: a socket of this user, mode `0600`, under the private runtime
/// directory; taken down by the retire door; and a name already bound is refused.
#[cfg(unix)]
#[test]
fn the_socket_is_this_users_alone_and_goes_with_its_endpoint() {
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
    let place = directory("socket");
    let (to_test, _links) = channel::<ToolLink>();
    let to_test = Mutex::new(to_test);
    let pipe = ToolPipe::start(&place, move |link| {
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
        ToolPipe::start(&place, |_| {}).is_err(),
        "a name already bound is refused, never taken over"
    );
    assert!(pipe.retire_within(PATIENCE));
    assert!(
        std::fs::symlink_metadata(&path).is_err(),
        "the retire door takes the name down"
    );
}
