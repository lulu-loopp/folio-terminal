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
    let refused = KeptBrowser::open(std::process::id(), 0).expect_err("not the browser");
    assert!(refused.contains("is not the browser"), "{refused}");
    assert!(
        KeptBrowser::open(0, 0).is_err(),
        "no process has id 0 to keep"
    );
}

/// RED (plant 2) — **the browser is ended only through the handle kept when it was
/// known to be the browser**, never through a process opened later by its number:
/// by then the number may be another program's (BMI §3; Codex finding 3).
/// `TerminateProcess` is called in one place, the kept browser's own
/// [`KeptProcess::terminate`], on its own handle; the ender ends the one it was
/// handed and opens nothing (Codex second review of the branch, item 5: the end is
/// the ender's, never the keeper's).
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
    let owners = terminations.owners(source_test::index());
    assert_eq!(terminations.len(), 1, "one termination, in one place");
    assert!(
        owners
            .keys()
            .all(|owner| owner.type_owner.as_deref() == Some("KeptBrowser")
                && owner.trait_name.as_deref() == Some("KeptProcess")
                && owner.name == "terminate"),
        "the termination is the kept browser's own: {owners:?}"
    );
    let ender = source_test::body(
        &ItemQuery::function("end_by_deadline").in_module("crate::blank_keeping"),
    );
    for opened in ["OpenProcess", "open(", "opened(", ".pid"] {
        assert!(
            !ender.contains(opened),
            "the ender looks the browser up again ({opened}) instead of ending the one it was handed"
        );
    }
    assert!(
        ender.contains("EnderCommand::Keep(kept)") && ender.contains("browser.terminate()"),
        "the ender ends the browser it was handed"
    );
    let keeper =
        source_test::body(&ItemQuery::type_item("Keeper").in_module("crate::blank_keeping"));
    assert!(
        !keeper.contains("KeptProcess") && !keeper.contains("E::Browser"),
        "the keeper holds no process to end: {keeper}"
    );
    // A process is opened by its number in two places only: the window thread's
    // keep, in the controller's completion, and the start-time sweep, which checks
    // the creation time its record holds. The termination opens nothing.
    let mut reopened: Vec<String> = [
        Pattern::path("KeptBrowser::opened"),
        Pattern::path("Self::opened"),
    ]
    .into_iter()
    .flat_map(|pattern| {
        source_test::found(Needle::new(pattern), View::Identifiers, Scope::Everything)
            .in_the_product(source_test::index())
            .owners(source_test::index())
            .into_keys()
            .map(|owner| {
                format!(
                    "{}::{}",
                    owner.type_owner.as_deref().unwrap_or("-"),
                    owner.name
                )
            })
            .collect::<Vec<_>>()
    })
    .collect();
    reopened.sort();
    assert_eq!(
        reopened,
        ["KeptBrowser::open", "WindowsSweep::end_browser"],
        "a process opened again by its number"
    );
}

/// RED (plant 10) — Codex review of the branch, item 2: **the browser reaches the
/// keeper as the handle the controller's own completion opened**, never as a
/// number a worker opens later. `KeptBrowser::open` is called in one place,
/// `keep_the_browser`, and that only from `controller_answered`, which the
/// completion calls before it does anything else; the keeper's command carries the
/// kept browser, and no number.
#[test]
fn the_browser_reaches_the_keeper_as_the_handle_its_controllers_completion_opened() {
    let callers = |pattern: Pattern| -> Vec<String> {
        source_test::found(Needle::new(pattern), View::Identifiers, Scope::Everything)
            .in_the_product(source_test::index())
            .owners(source_test::index())
            .into_keys()
            .map(|owner| format!("{}::{}", owner.module_path, owner.name))
            .collect()
    };
    assert_eq!(
        callers(Pattern::path("KeptBrowser::open")),
        vec!["crate::webview::keep_the_browser".to_owned()]
    );
    // `keep_the_browser(` is also its own declaration, which owns itself.
    assert_eq!(
        callers(Pattern::call("keep_the_browser")),
        vec![
            "crate::webview::controller_answered".to_owned(),
            "crate::webview::keep_the_browser".to_owned()
        ]
    );
    let request = source_test::body(
        &ItemQuery::method("WebHost", "request_controller").in_module("crate::webview"),
    );
    let answered = request
        .find("controller_answered(")
        .expect("the completion answers the controller");
    let delivered = request
        .find("sink.deliver(")
        .expect("the completion delivers the controller");
    assert!(
        answered < delivered,
        "the browser is kept before the controller is handed on"
    );
    let keep = source_test::squeezed_body(
        &ItemQuery::function("keep_the_browser").in_module("crate::webview"),
    );
    assert!(
        keep.contains("owner.keeper.keep(browser)") && keep.contains("ifagain==pid"),
        "the handle is handed over, once the engine named the same number again"
    );
    let command = source_test::squeezed(source_test::body(
        &ItemQuery::type_item("KeeperCommand").in_module("crate::blank_keeping"),
    ));
    assert!(command.contains("Identify{"), "{command}");
    assert!(
        !command.contains("pid"),
        "a number in the keeper's command: {command}"
    );
}

/// Codex review of the branch, item 3: **a Folio is looked at with the least
/// rights that answer**, and what it answers is told apart: this process runs; no
/// process has id 0; this process's id with another creation time is another
/// process — the recorded one is gone.
#[test]
fn a_recorded_process_is_alive_dead_or_unknown() {
    let me = this_instance().expect("this process's times");
    let (alive, dead, other) = on_a_worker(move |worker| {
        (
            observe(worker, me).0,
            observe(worker, ProcessIdentity { pid: 0, created: 1 }).0,
            observe(
                worker,
                ProcessIdentity {
                    pid: me.pid,
                    created: me.created + 1,
                },
            )
            .0,
        )
    });
    assert_eq!(alive, SweepLiveness::Alive);
    assert_eq!(dead, SweepLiveness::Dead);
    assert_eq!(other, SweepLiveness::Dead);
}

/// Codex review of the branch, item 3: **a folder a browser still runs on is told
/// by its lock** — `EBWebView\lockfile`, held open for writing and shared for
/// reading only, as Chromium holds it — and one nobody holds is not.
#[test]
fn a_folder_whose_lock_is_held_is_in_use() {
    use std::os::windows::fs::OpenOptionsExt as _;
    const FILE_SHARE_READ: u32 = 1;
    let folder = bt_testpath::temp_path("bt-platform-blank-lock");
    std::fs::create_dir_all(folder.join("EBWebView")).expect("the folder");
    assert_eq!(lock_held(&folder), SweepLiveness::Dead, "no lock file");
    let held = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(FILE_SHARE_READ)
        .open(folder.join("EBWebView").join("lockfile"))
        .expect("the lock, held as a browser holds it");
    assert_eq!(lock_held(&folder), SweepLiveness::Alive);
    drop(held);
    assert_eq!(
        lock_held(&folder),
        SweepLiveness::Dead,
        "a lock file nobody holds"
    );
    std::fs::remove_dir_all(&folder).expect("the test's own folder");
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

// ── The reservation (Codex second review of the branch, item 4) ────────────

/// A record of `id`'s folder under `root`, of a Folio that is not running.
fn record_under(root: &Path, id: &str) -> (BlankRecord, PathBuf) {
    (
        BlankRecord {
            id: id.to_owned(),
            folder: root.join(id),
            folio: ProcessIdentity { pid: 0, created: 1 },
            browser: None,
        },
        crate::blank_record_path(root, id),
    )
}

/// RED (plant 12) — Codex second review of the branch, item 4: **the folder is
/// made before any record names it.** At the moment between the two writes — where
/// a crash would stop it — the folder is there and empty and no record exists, so a
/// stop there can never leave a record naming a folder that was there before; after
/// it, the record names the folder.
///
/// Windows only (there is no Blank keeper on macOS until ticket 14).
#[test]
fn the_folder_is_made_before_any_record_names_it() {
    let root = bt_testpath::temp_path("bt-platform-blank-reserve");
    let (record, record_path) = record_under(&root, "fresh");
    let (folder, path) = (record.folder.clone(), record_path.clone());
    let (between, done) = on_a_worker(move |worker| {
        let mut between = None;
        let done = reserve_fresh(
            worker,
            &record_path,
            &record,
            &[],
            &mut || {
                let empty =
                    std::fs::read_dir(&folder).is_ok_and(|mut entries| entries.next().is_none());
                between = Some((folder.is_dir(), empty, record_path.exists()));
            },
            &final_path_of,
        );
        (between, done)
    });
    assert_eq!(done, Ok(()));
    assert_eq!(
        between,
        Some((true, true, false)),
        "between the two writes: the folder made and empty, no record yet"
    );
    let written = std::fs::read_to_string(&path).expect("the record");
    let parsed = BlankRecord::parse(&written).expect("a whole record");
    assert_eq!(parsed.folder, root.join("fresh"));
    std::fs::remove_dir_all(&root).expect("the test's own root");
}

/// Codex second review of the branch, item 4: **a reservation stopped between its
/// two writes** — simulated by a stop (a panic) at that very point — leaves a
/// folder no record names: the next start's sweep never touches it, and a later
/// reservation of the same id is refused with nothing written.
#[test]
fn an_interrupted_reservation_leaves_a_folder_nothing_deletes() {
    let root = bt_testpath::temp_path("bt-platform-blank-interrupted");
    let (record, record_path) = record_under(&root, "cut");
    let (again, again_path) = (record.clone(), record_path.clone());
    let stopped = crate::spawn_at_priority(
        "blank-keeper-test",
        crate::ThreadPriority::BelowNormal,
        move |worker| {
            let _ = reserve_fresh(
                worker,
                &record_path,
                &record,
                &[],
                &mut || panic!("the process stops between the two writes"),
                &final_path_of,
            );
        },
    )
    .expect("the door starts a thread")
    .join();
    assert!(stopped.is_err(), "the stand-in stop happened");
    let folder = root.join("cut");
    assert!(
        folder.is_dir() && !again_path.exists(),
        "a folder no record names"
    );
    let swept_root = root.clone();
    let report = on_a_worker(move |worker| sweep_blank_browsers(worker, &swept_root));
    assert!(report.cleaned.is_empty(), "{report:?}");
    assert!(
        folder.is_dir(),
        "the sweep deletes only what a record names"
    );
    let refused = on_a_worker(move |worker| {
        reserve_fresh(worker, &again_path, &again, &[], &mut || {}, &final_path_of)
    });
    assert!(refused.is_err(), "the same id again is not a fresh folder");
    assert!(
        !crate::blank_record_path(&root, "cut").exists(),
        "and no record was written for it"
    );
    std::fs::remove_dir_all(&root).expect("the test's own root");
}

/// RED (plant 18) — Codex second review of the branch, item 4:
/// **an existing record is never replaced.** A record already there for the id is
/// another owner's cleanup evidence: the reservation is refused, the record left
/// byte for byte, and the folder made for it removed again.
#[test]
fn an_existing_record_is_another_owners_and_never_replaced() {
    let root = bt_testpath::temp_path("bt-platform-blank-existing-record");
    std::fs::create_dir_all(&root).expect("the root");
    let (record, record_path) = record_under(&root, "taken");
    let theirs = BlankRecord {
        folio: ProcessIdentity {
            pid: 4242,
            created: 99,
        },
        ..record.clone()
    }
    .to_text()
    .expect("writable");
    std::fs::write(&record_path, &theirs).expect("another owner's record");
    let path = record_path.clone();
    let refused = on_a_worker(move |worker| {
        reserve_fresh(worker, &path, &record, &[], &mut || {}, &final_path_of)
    });
    let why = refused.expect_err("a record already there is refused");
    assert!(why.contains("another id"), "{why}");
    assert_eq!(
        std::fs::read_to_string(&record_path).expect("their record"),
        theirs,
        "left as it was"
    );
    assert!(
        !root.join("taken").exists(),
        "the folder made for it went again"
    );
    std::fs::remove_dir_all(&root).expect("the test's own root");
}

/// RED (plant 13) — Codex second review of the branch, item 4: **a Blank root
/// reached through a junction inside an occupied folder is refused** before
/// anything is made. `link` is a directory junction to `named`, a named profile's
/// folder; the Blank root `link\blanks` spells nothing like `named`, but resolved
/// through the file system it is inside it. The same root beside an unrelated
/// folder is reserved.
#[test]
fn a_blank_root_through_a_junction_into_another_profiles_folder_is_refused() {
    let base = bt_testpath::temp_path("bt-platform-blank-alias");
    let named = base.join("named");
    std::fs::create_dir_all(&named).expect("the named profile's folder");
    let link = base.join("link");
    let made = bt_pty::test_shell::Hygiene::new()
        .command(r"C:\Windows\System32\cmd.exe", crate::quiet_command)
        .args(["/C", "mklink", "/J"])
        .arg(&link)
        .arg(&named)
        .output()
        .expect("cmd runs");
    assert!(
        made.status.success(),
        "a junction needs no privilege: {}",
        String::from_utf8_lossy(&made.stderr)
    );
    let root = link.join("blanks");
    let (record, record_path) = record_under(&root, "aliased");
    assert!(
        !crate::FolderKey::of(&root.join("aliased"))
            .expect("a key")
            .overlaps(&crate::FolderKey::of(&named).expect("a key")),
        "by spelling alone they do not overlap"
    );
    let beside = vec![named.clone()];
    let (path, mine) = (record_path.clone(), record.clone());
    let refused = on_a_worker(move |worker| {
        reserve_fresh(worker, &path, &mine, &beside, &mut || {}, &final_path_of)
    });
    let why = refused.expect_err("an aliased root is refused");
    assert!(why.contains("another profile"), "{why}");
    assert!(!named.join("blanks").exists(), "nothing was made inside it");
    assert!(!record_path.exists(), "and no record written");

    let elsewhere = vec![base.join("other")];
    let reserved = on_a_worker(move |worker| {
        reserve_fresh(
            worker,
            &record_path,
            &record,
            &elsewhere,
            &mut || {},
            &final_path_of,
        )
    });
    assert_eq!(
        reserved,
        Ok(()),
        "beside an unrelated folder it is reserved"
    );
    std::fs::remove_dir(&link).expect("the junction itself");
    std::fs::remove_dir_all(&base).expect("the test's own folder");
}

/// The product's resolver, for the reservations these tests make through it.
fn final_path_of(at: &Path) -> std::io::Result<PathBuf> {
    std::fs::canonicalize(at)
}

/// RED (plant 19) — Codex third pass on the branch: **an ancestor that is there but
/// cannot be resolved refuses the reservation, with nothing made or written.** The
/// resolver answers "access denied" for the Blank root, which exists (a directory
/// this account may not open, or a junction it may not follow, would answer so); a
/// walk that took every failure for a missing component would climb above it and
/// compare a spelling that may hide another profile's folder. A component that is
/// truly missing is still climbed past: the same reservation under a root not made
/// yet is answered by the root's existing parent.
#[test]
fn an_ancestor_that_cannot_be_resolved_refuses_the_reservation() {
    let base = bt_testpath::temp_path("bt-platform-blank-unresolved");
    let root = base.join("blanks");
    std::fs::create_dir_all(&root).expect("the Blank root");
    let (record, record_path) = record_under(&root, "hidden");
    let (path, mine, denied) = (record_path.clone(), record.clone(), root.clone());
    let refused = on_a_worker(move |worker| {
        reserve_fresh(worker, &path, &mine, &[], &mut || {}, &|at: &Path| {
            if at == denied {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            } else {
                std::fs::canonicalize(at)
            }
        })
    });
    let why = refused.expect_err("an existing root that cannot be resolved is refused");
    assert!(why.contains("could not be resolved"), "{why}");
    assert!(!record.folder.exists(), "no folder was made");
    assert!(!record_path.exists(), "and no record written");

    let unmade = base.join("not-yet").join("blanks");
    let (later, later_path) = record_under(&unmade, "climbed");
    let (folder, path) = (later.folder.clone(), later_path.clone());
    let reserved = on_a_worker(move |worker| {
        reserve_fresh(worker, &later_path, &later, &[], &mut || {}, &final_path_of)
    });
    assert_eq!(reserved, Ok(()), "missing components are climbed past");
    assert!(
        folder.is_dir() && path.exists(),
        "the folder and its record are made"
    );
    std::fs::remove_dir_all(&base).expect("the test's own folder");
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

/// The upgrade of one connection on `listener`, answered; the stream after it.
fn accept_upgrade(listener: &std::net::TcpListener) -> std::net::TcpStream {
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
    stream
}

/// One frame the client sent: its opcode and its unmasked payload.
fn read_frame(stream: &mut std::net::TcpStream) -> (u8, Vec<u8>) {
    use std::io::Read;
    let mut head = [0u8; 2];
    stream.read_exact(&mut head).expect("a frame's head");
    assert_eq!(head[1] & 0x80, 0x80, "a client's frame is masked");
    let length = usize::from(head[1] & 0x7f);
    assert!(length < 126, "a short frame");
    let mut mask = [0u8; 4];
    stream.read_exact(&mut mask).expect("the mask");
    let mut body = vec![0u8; length];
    stream.read_exact(&mut body).expect("the body");
    for (at, byte) in body.iter_mut().enumerate() {
        *byte ^= mask[at % 4];
    }
    (head[0] & 0x0f, body)
}

/// One short server frame.
fn write_frame(stream: &mut std::net::TcpStream, fin: bool, opcode: u8, payload: &[u8]) {
    use std::io::Write;
    let length = u8::try_from(payload.len()).expect("a short frame");
    assert!(length < 126);
    stream
        .write_all(&[if fin { 0x80 } else { 0 } | opcode, length])
        .expect("the head");
    stream.write_all(payload).expect("the payload");
}

/// Codex review of the branch, item 8: **a message in fragments, with a ping
/// between them, is read whole**, and the stack answers the ping itself.
#[test]
fn a_fragmented_message_with_a_ping_between_its_pieces_is_read_whole() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let server = crate::spawn_at_priority(
        "blank-keeper-test-server",
        crate::ThreadPriority::BelowNormal,
        move |_| {
            let mut stream = accept_upgrade(&listener);
            write_frame(&mut stream, false, 0x1, b"hel");
            write_frame(&mut stream, true, 0x9, b"p");
            write_frame(&mut stream, true, 0x0, b"lo");
            let pong = read_frame(&mut stream);
            write_frame(&mut stream, true, 0x8, &[0x03, 0xE8]);
            pong
        },
    )
    .expect("the door starts a thread");
    let (message, closed) = on_a_worker(move |worker| {
        let socket = LoopbackSocket::connect(worker, port, "/devtools/browser/test")
            .expect("the upgrade went through");
        (socket.receive(), socket.receive())
    });
    assert_eq!(message, Ok(Some("hello".to_owned())));
    assert_eq!(closed, Ok(None));
    assert_eq!(
        server.join().expect("the server did not panic"),
        (0xA, b"p".to_vec()),
        "the ping was answered with its own payload"
    );
}

/// Codex review of the branch, item 8: **the socket's handles are closed only once
/// its reader has let go** — the keeper's teardown asks the writer for the
/// WebSocket's close and never closes the socket under a receive in flight; the far
/// side's answer ends the reader, and the last holder closes it. No plant: the old
/// teardown (the keeper closing the handles while the reader received) cannot be
/// written against a socket its threads own by `Arc` without `unsafe`, which is the
/// fix; against the code before it this test does not compile.
#[test]
fn the_socket_is_closed_only_after_its_reader_let_go() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let (got_close, close_heard) = std::sync::mpsc::channel();
    let (answer, answer_now) = std::sync::mpsc::channel::<()>();
    let server = crate::spawn_at_priority(
        "blank-keeper-test-server",
        crate::ThreadPriority::BelowNormal,
        move |_| {
            let mut stream = accept_upgrade(&listener);
            let (opcode, _) = read_frame(&mut stream);
            got_close.send(opcode).expect("the test listens");
            answer_now.recv().expect("the test answers");
            write_frame(&mut stream, true, 0x8, &[0x03, 0xE8]);
        },
    )
    .expect("the door starts a thread");
    let socket = Arc::new(
        on_a_worker(move |worker| LoopbackSocket::connect(worker, port, "/devtools/browser/test"))
            .expect("the upgrade went through"),
    );
    let watched = Arc::downgrade(&socket);
    let (into, inbox) = std::sync::mpsc::channel();
    let (writer, [writing, reading]) = start_connection(socket, &into).expect("two threads");
    writer
        .send(WriterOrder::Shutdown)
        .expect("the writer listens");
    assert_eq!(
        close_heard.recv().expect("the server heard"),
        0x8,
        "the WebSocket's close"
    );
    writing.join().expect("the writer ended");
    assert!(
        watched.upgrade().is_some(),
        "the reader, still receiving, holds the socket: it is not closed under it"
    );
    answer.send(()).expect("the server answers");
    assert!(matches!(
        inbox.recv().expect("the reader said"),
        KeeperCommand::ConnectionLost(_)
    ));
    reading.join().expect("the reader ended");
    assert!(
        watched.upgrade().is_none(),
        "closed by the last holder, once the reader let go"
    );
    server.join().expect("the server did not panic");
}

/// Codex review of the branch, item 8: **the browser vanishing during a receive
/// ends the reader with the loss said**, once.
#[test]
fn the_far_side_vanishing_during_a_receive_ends_the_reader() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a loopback port");
    let port = listener.local_addr().expect("its address").port();
    let (vanish, vanish_now) = std::sync::mpsc::channel::<()>();
    let server = crate::spawn_at_priority(
        "blank-keeper-test-server",
        crate::ThreadPriority::BelowNormal,
        move |_| {
            let stream = accept_upgrade(&listener);
            vanish_now.recv().expect("the test says when");
            stream
                .shutdown(std::net::Shutdown::Both)
                .expect("the far side goes");
        },
    )
    .expect("the door starts a thread");
    let socket = Arc::new(
        on_a_worker(move |worker| LoopbackSocket::connect(worker, port, "/devtools/browser/test"))
            .expect("the upgrade went through"),
    );
    let (into, inbox) = std::sync::mpsc::channel();
    let (writer, [writing, reading]) = start_connection(socket, &into).expect("two threads");
    vanish.send(()).expect("the server listens");
    assert!(matches!(
        inbox.recv().expect("the reader said"),
        KeeperCommand::ConnectionLost(_)
    ));
    reading.join().expect("the reader ended");
    drop(writer);
    writing.join().expect("the writer ended");
    assert!(inbox.try_recv().is_err(), "the loss is said once");
    server.join().expect("the server did not panic");
}
