//! The keeper's Windows arm (0.5.0 ticket 6, contract C4): a process kept only when
//! it is the browser, the kill only through the kept handle, and the next start's
//! sweep on a real folder. The real engine's endpoint, close and kill are
//! `webview::webview2_runtime_probe`'s.

use super::*;
use bt_source::{ItemQuery, Needle, Pattern, Scope, View};

use crate::source_test;

/// Run `body` on a worker the thread door starts.
fn on_a_worker<T: Send + 'static>(body: impl FnOnce(&WorkerCtx) -> T + Send + 'static) -> T {
    crate::spawn_at_priority(
        "blank-keeper-test",
        crate::ThreadPriority::BelowNormal,
        body,
    )
    .expect("the door starts a thread")
    .join()
    .expect("the worker did not panic")
}

#[test]
fn this_instance_is_named_by_its_id_and_its_creation_time() {
    let me = this_instance().expect("this process's times");
    assert_eq!(me.pid, std::process::id());
    let opened = KeptBrowser::opened(me.pid).expect("this process opens");
    assert_eq!(opened.identity(), me);
    assert!(file_time_now() >= me.created);
    let alive = on_a_worker(move |worker| !opened.exited_within(worker, Duration::ZERO));
    assert!(alive);
}

/// A process the engine names by number is kept only if it is the runtime's
/// browser: this test's own process is not, so it is not kept — and what is not
/// kept is never ended.
#[test]
fn a_process_that_is_not_the_browser_is_not_kept() {
    let refused = on_a_worker(|worker| KeptBrowser::open(worker, std::process::id(), 0))
        .expect_err("not the browser");
    assert!(refused.contains("is not the browser"), "{refused}");
    assert!(
        on_a_worker(|worker| KeptBrowser::open(worker, 0, 0)).is_err(),
        "no process has id 0 to keep"
    );
}

/// RED (plant 2) — **the browser is ended only through the handle kept when it was
/// known to be the browser**, never through a process opened later by its number:
/// by then the number may be another program's (BMI §3; Codex finding 3).
/// `TerminateProcess` is called in one place, [`KeptBrowser::terminate`], on its
/// own handle; the keeper's close ends `self.browser`, the one it kept, and opens
/// nothing.
///
/// Windows only (there is no Blank keeper on macOS until ticket 14).
#[test]
fn the_browser_is_ended_only_through_the_handle_kept_when_it_was_known() {
    let terminations = source_test::found(
        Needle::new(Pattern::call("TerminateProcess")),
        View::Identifiers,
        Scope::Module("crate::blank_keeper".to_owned()),
    )
    .in_the_product(source_test::index());
    assert_eq!(terminations.len(), 1, "one termination, in one place");
    let terminate = source_test::body(
        &ItemQuery::method("KeptBrowser", "terminate").in_module("crate::blank_keeper"),
    );
    assert!(
        terminate.contains("TerminateProcess(self.raw()"),
        "the termination is of the kept handle"
    );
    let close =
        source_test::body(&ItemQuery::method("Keeper", "close").in_module("crate::blank_keeper"));
    for opened in ["OpenProcess", "KeptBrowser::open", "opened(", ".pid"] {
        assert!(
            !close.contains(opened),
            "the keeper's close looks the browser up again ({opened}) instead of ending the one it kept"
        );
    }
    assert!(
        close.contains("let Some(browser) = &self.browser")
            && close.contains("browser.terminate()"),
        "the keeper's close ends the browser it kept"
    );
}

/// The next start's sweep on a real folder: a record of a Folio that is not
/// running, whose browser never started, has its folder deleted and then the
/// record; a folder no record names is never touched.
#[test]
fn the_sweep_deletes_a_dead_instances_folder_and_then_its_record() {
    let root = bt_testpath::temp_path("bt-platform-blank-sweep");
    let orphan = root.join("orphan");
    let bystander = root.join("bystander");
    std::fs::create_dir_all(orphan.join("EBWebView")).expect("the orphan's folder");
    std::fs::create_dir_all(&bystander).expect("a folder no record names");
    std::fs::write(
        orphan.join("EBWebView").join("DevToolsActivePort"),
        "9333\n/x\n",
    )
    .expect("a stale port file");
    // A Folio that is not running: no process has id 0.
    let record = BlankRecord {
        id: "orphan".to_owned(),
        folder: orphan.clone(),
        folio: ProcessIdentity { pid: 0, created: 1 },
        browser: None,
    };
    let record_path = crate::blank_record_path(&root, "orphan");
    std::fs::write(&record_path, record.to_text().expect("writable")).expect("the record");
    let swept_root = root.clone();
    let report = on_a_worker(move |worker| sweep_blank_browsers(worker, &swept_root));
    assert_eq!(report.cleaned, vec![record_path.clone()], "{report:?}");
    assert!(!orphan.exists(), "the orphan's folder is gone");
    assert!(!record_path.exists(), "the record went last");
    assert!(
        bystander.exists(),
        "a folder no record names is never touched"
    );
    std::fs::remove_dir_all(&root).expect("the test's own root");
}

/// A record of this very Folio, still running, is another instance's to clean.
#[test]
fn the_sweep_leaves_a_running_instances_record() {
    let root = bt_testpath::temp_path("bt-platform-blank-sweep-running");
    let folder = root.join("mine");
    std::fs::create_dir_all(&folder).expect("the folder");
    let record = BlankRecord {
        id: "mine".to_owned(),
        folder: folder.clone(),
        folio: this_instance().expect("this process's times"),
        browser: None,
    };
    let record_path = crate::blank_record_path(&root, "mine");
    std::fs::write(&record_path, record.to_text().expect("writable")).expect("the record");
    let swept_root = root.clone();
    let report = on_a_worker(move |worker| sweep_blank_browsers(worker, &swept_root));
    assert_eq!(report.another_instance, vec![record_path.clone()]);
    assert!(folder.exists() && record_path.exists());
    std::fs::remove_dir_all(&root).expect("the test's own root");
}

/// RFC 6455's key suffix, which the server's accept key hashes with the client's.
const WEBSOCKET_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// SHA-1 of `bytes`, by the system's own provider.
fn sha1_digest(bytes: &[u8]) -> [u8; 20] {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA1_ALG_HANDLE, BCryptHash};
    let mut digest = [0u8; 20];
    // SAFETY: the system's SHA-1 pseudo-handle, an input slice and an output of
    // SHA-1's length.
    let status = unsafe { BCryptHash(BCRYPT_SHA1_ALG_HANDLE, None, bytes, &mut digest) };
    assert!(status.is_ok(), "BCryptHash: {status:?}");
    digest
}

/// Standard base64 with padding.
fn base64_padded(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let word = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for at in 0..4 {
            if at <= chunk.len() {
                out.push(char::from(
                    ALPHABET[((word >> (18 - 6 * at)) & 63) as usize],
                ));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[test]
fn the_test_servers_accept_key_is_rfc_6455s() {
    // RFC 6455 section 1.3's worked example.
    let key = "dGhlIHNhbXBsZSBub25jZQ==";
    assert_eq!(
        base64_padded(&sha1_digest(format!("{key}{WEBSOCKET_GUID}").as_bytes())),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo="
    );
}

/// One WebSocket connection served on `listener`: the upgrade answered, one masked
/// text frame read, `reply` sent as one text frame, then a close frame. Answers the
/// text it read.
fn serve_one_connection(listener: &std::net::TcpListener, reply: &str) -> String {
    use std::io::{Read, Write};
    let (mut stream, _) = listener.accept().expect("a connection");
    let mut request = Vec::new();
    let mut byte = [0u8; 1];
    while !request.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).expect("the upgrade request");
        request.push(byte[0]);
    }
    let request = String::from_utf8(request).expect("the request is text");
    let key = request
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            name.trim()
                .eq_ignore_ascii_case("sec-websocket-key")
                .then(|| value.trim().to_owned())
        })
        .expect("the client's key");
    let accept = base64_padded(&sha1_digest(format!("{key}{WEBSOCKET_GUID}").as_bytes()));
    write!(
        stream,
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    )
    .expect("the upgrade's answer");
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).expect("a frame's head");
    assert_eq!(head[0], 0x81, "one whole text frame");
    assert_eq!(head[1] & 0x80, 0x80, "a client's frame is masked");
    let length = usize::from(head[1] & 0x7f);
    assert!(length < 126, "a short message");
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask).expect("the mask");
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).expect("the body");
    for (at, byte) in body.iter_mut().enumerate() {
        *byte ^= mask[at % 4];
    }
    let reply_length = u8::try_from(reply.len()).expect("a short reply");
    assert!(reply_length < 126);
    stream
        .write_all(&[0x81, reply_length])
        .expect("the reply's head");
    stream.write_all(reply.as_bytes()).expect("the reply");
    // A close frame, status 1000.
    stream.write_all(&[0x88, 2, 0x03, 0xE8]).expect("the close");
    String::from_utf8(body).expect("the message is text")
}

/// **Folio's own connection to a Blank browser, on a real loopback WebSocket**:
/// the upgrade carries the accept key the server computes, a text message goes
/// each way, and the far side's close frame ends the reader with `Ok(None)` —
/// the stack's own framing, under the keeper's reader.
#[test]
fn folios_connection_carries_a_message_each_way_and_the_close() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let server = crate::spawn_at_priority(
        "blank-keeper-test-server",
        crate::ThreadPriority::BelowNormal,
        move |_| serve_one_connection(&listener, "world"),
    )
    .expect("the door starts a thread");
    let (received, closed) = on_a_worker(move |worker| {
        let socket = LoopbackSocket::connect(worker, port, "/devtools/browser/test")
            .expect("the upgrade went through");
        socket.send("hello").expect("sent");
        let received = socket.receive().expect("a message");
        let closed = socket.receive().expect("the close");
        (received, closed)
    });
    assert_eq!(received.as_deref(), Some("world"));
    assert_eq!(closed, None, "the far side's close ends the reader");
    assert_eq!(server.join().expect("the server did not panic"), "hello");
}
