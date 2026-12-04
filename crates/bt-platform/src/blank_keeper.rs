//! **The keeper of one Blank browser: its record, its kept process handle, Folio's
//! own CDP connection, its close and its cleanup** (0.5.0 ticket 6, contract C4;
//! `docs/plans/design/browser-multi-instance-2026-11-30.md`, BMI, §3, §8).
//!
//! The Windows arm of what [`crate::browser_environment`] and
//! [`crate::devtools_endpoint`] state. Everything here that waits — the file
//! system, a socket, a process's exit — runs on one worker per Blank
//! environment, started through the thread door, never on the window thread
//! that pumps COM messages (BMI §8). The window thread's half (the environment's
//! COM reference and its `BrowserProcessExited` subscription) is `webview.rs`'s;
//! the two speak through [`KeeperCommand`] and [`KeeperReport`].
//!
//! The keeper's steps, each idempotent and recorded as run (BMI §3, *The close,
//! step by step*):
//!
//! 1. the cleanup record is written **before** the environment is created;
//! 2. once the first controller exists, the browser's process is opened by the id
//!    the engine reports, checked (alive, the runtime's browser executable,
//!    created after Folio asked) and **kept** — the kill goes only through this
//!    handle, never through a later lookup of the number — and the record is
//!    rewritten with its identity;
//! 3. with an endpoint: the port is read from `<folder>\EBWebView\DevToolsActivePort`,
//!    checked by `/json/version` over loopback, Folio's own CDP connection opened
//!    with the download rule, and only then is the endpoint reported;
//! 4. at the close: `Browser.close` over that connection, then, past
//!    [`BROWSER_CLOSE_BOUND`], `TerminateProcess` through the kept handle — which
//!    only starts the termination;
//! 5. once the window thread has seen `BrowserProcessExited` — the only event that
//!    authorises it — the folder is deleted, retried, and the record removed last.

use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{FILETIME, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_DISABLE_REDIRECTS, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WINHTTP_WEB_SOCKET_BUFFER_TYPE,
    WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE, WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS,
    WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE, WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WinHttpWebSocketClose, WinHttpWebSocketCompleteUpgrade,
    WinHttpWebSocketReceive, WinHttpWebSocketSend,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::admission::WorkerCtx;
use crate::{
    BlankRecord, BlankSweepMachine, BrowserEnd, CdpAction, CdpSession, PolicyFinding,
    PolicyFindings, PolicyRoot, PortFile, ProcessIdentity, SweepReport, WEBVIEW2_POLICIES,
    devtools_port_file, is_the_browser, policy_value_names, version_answer_matches,
};

/// **How long the browser has to exit on its own after `Browser.close`** before it
/// is ended through the kept handle (S-1: a clean exit took 170–220 ms).
pub const BROWSER_CLOSE_BOUND: Duration = Duration::from_millis(1500);

/// How long a loopback request, the WebSocket's upgrade or one send may take.
pub const LOOPBACK_BOUND: Duration = Duration::from_secs(2);

/// How long the port file is waited for after the first controller exists, and how
/// often it is looked at in that time (the file appears while that controller is
/// being made, S-1).
pub const PORT_FILE_PATIENCE: Duration = Duration::from_secs(3);
const PORT_FILE_LOOK: Duration = Duration::from_millis(50);

/// How long the sweep waits for a recorded browser it ended to exit.
const SWEEP_EXIT_BOUND: Duration = Duration::from_secs(5);

/// The pause between two tries of a folder's deletion.
const DELETION_PAUSE: Duration = Duration::from_millis(200);

/// The most one protocol message may be before the connection is called lost.
const MESSAGE_CEILING: usize = 1 << 20;

// ── The process's identity ──────────────────────────────────────────────────

fn filetime(time: FILETIME) -> u64 {
    (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime)
}

/// **Now, in the system's file time** — what a browser's creation time is
/// compared with.
#[must_use]
pub fn file_time_now() -> u64 {
    // SAFETY: no argument; the call only reads the clock.
    filetime(unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() })
}

fn creation_time(handle: HANDLE) -> Result<u64, String> {
    let (mut created, mut exited, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: `handle` is a live process handle with query rights; the four out
    // parameters are writable locals.
    unsafe {
        GetProcessTimes(
            handle,
            &raw mut created,
            &raw mut exited,
            &raw mut kernel,
            &raw mut user,
        )
    }
    .map_err(|error| format!("GetProcessTimes: {error}"))?;
    Ok(filetime(created))
}

fn image(handle: HANDLE) -> Result<PathBuf, String> {
    let mut buffer = vec![0u16; 32_768];
    let mut length = u32::try_from(buffer.len()).unwrap_or(u32::MAX);
    // SAFETY: a live process handle with query rights, a buffer of `length` units.
    unsafe {
        QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &raw mut length,
        )
    }
    .map_err(|error| format!("QueryFullProcessImageNameW: {error}"))?;
    buffer.truncate(length as usize);
    Ok(PathBuf::from(std::ffi::OsString::from_wide(&buffer)))
}

/// **This Folio instance's identity**, as its cleanup records name it.
///
/// # Errors
///
/// The system's refusal to say when this process was created.
pub fn this_instance() -> Result<ProcessIdentity, String> {
    // SAFETY: the pseudo-handle of this process needs no close.
    let handle = unsafe { GetCurrentProcess() };
    Ok(ProcessIdentity {
        pid: std::process::id(),
        created: creation_time(handle)?,
    })
}

/// **A process held by a handle opened while it was known to be the browser** —
/// the only authority Folio has to end it (BMI §3; Codex finding 3).
#[derive(Debug)]
pub struct KeptBrowser {
    handle: OwnedHandle,
    identity: ProcessIdentity,
}

impl KeptBrowser {
    /// **Open the browser the engine named by `pid`**, and keep it only if it is
    /// alive, its image is the runtime's browser and it was created no earlier
    /// than `asked_at` (the moment Folio asked for its environment). A process that
    /// fails any of these is not kept, so it is never ended.
    ///
    /// # Errors
    ///
    /// Why the process is not the browser, or could not be opened.
    pub fn open(worker: &WorkerCtx, pid: u32, asked_at: u64) -> Result<Self, String> {
        let kept = Self::opened(pid)?;
        let image = image(kept.raw())?;
        if !is_the_browser(&image, kept.identity.created, asked_at) {
            return Err(format!(
                "process {pid} ({}) is not the browser this environment started",
                image.display()
            ));
        }
        if kept.exited_within(worker, Duration::ZERO) {
            return Err(format!("process {pid} has already exited"));
        }
        Ok(kept)
    }

    /// **Open the process `pid` without asking what it is** — for watching it, and for
    /// [`Self::open`] and the sweep to check before either keeps it.
    pub(crate) fn opened(pid: u32) -> Result<Self, String> {
        // SAFETY: rights to read its times and image, wait on it and end it; on
        // success the handle is moved into an `OwnedHandle`, which closes it once.
        let handle = unsafe {
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
                false,
                pid,
            )
        }
        .map_err(|error| format!("OpenProcess({pid}): {error}"))?;
        // SAFETY: `handle` was just returned open and nothing else owns it.
        let handle = unsafe { OwnedHandle::from_raw_handle(handle.0) };
        let created = creation_time(HANDLE(handle.as_raw_handle()))?;
        Ok(Self {
            handle,
            identity: ProcessIdentity { pid, created },
        })
    }

    fn raw(&self) -> HANDLE {
        HANDLE(self.handle.as_raw_handle())
    }

    /// Who it is.
    #[must_use]
    pub const fn identity(&self) -> ProcessIdentity {
        self.identity
    }

    /// Whether it has exited within `patience`.
    #[must_use]
    pub fn exited_within(&self, _worker: &WorkerCtx, patience: Duration) -> bool {
        let milliseconds = u32::try_from(patience.as_millis()).unwrap_or(u32::MAX - 1);
        // SAFETY: the kept handle is live and has synchronize rights; the wait is
        // bounded by `milliseconds`.
        let waited = unsafe { WaitForSingleObject(self.raw(), milliseconds) };
        waited == WAIT_OBJECT_0
    }

    /// **End it, through the kept handle.** This only starts the termination
    /// (Microsoft's `TerminateProcess` page): its return is not the browser's exit.
    ///
    /// # Errors
    ///
    /// The system's refusal.
    pub fn terminate(&self) -> Result<(), String> {
        // SAFETY: the kept handle is live and has terminate rights.
        unsafe { TerminateProcess(self.raw(), 1) }
            .map_err(|error| format!("TerminateProcess: {error}"))
    }
}

// ── Loopback HTTP and WebSocket ─────────────────────────────────────────────

/// A WinHTTP handle that closes itself.
struct Internet(*mut c_void);

// SAFETY: a WinHTTP handle may be used from any thread; WinHTTP allows one send and
// one receive outstanding at a time on a WebSocket handle, which is how the keeper
// and its reader share one (BMI §8).
unsafe impl Send for Internet {}
// SAFETY: as above.
unsafe impl Sync for Internet {}

impl Drop for Internet {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle WinHTTP returned, closed once, by its one owner.
            let _ = unsafe { WinHttpCloseHandle(self.0) };
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn opened(handle: *mut c_void, what: &str) -> Result<Internet, String> {
    if handle.is_null() {
        Err(format!("{what}: {}", std::io::Error::last_os_error()))
    } else {
        Ok(Internet(handle))
    }
}

/// **One request to `http://127.0.0.1:<port><path>`**, sent and its response
/// read up to the status: no proxy, no redirects, every phase bounded (BMI §8:
/// not the product's `https_get`, which uses the automatic proxy and TLS).
fn loopback_request(
    port: u16,
    path: &str,
    upgrade: bool,
) -> Result<(Internet, Internet, Internet), String> {
    let agent = wide("Folio");
    // SAFETY: a live, NUL-terminated agent name; no proxy names.
    let session = opened(
        unsafe {
            WinHttpOpen(
                PCWSTR(agent.as_ptr()),
                WINHTTP_ACCESS_TYPE_NO_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        },
        "WinHttpOpen",
    )?;
    let phase = i32::try_from(LOOPBACK_BOUND.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: a live session handle.
    unsafe { WinHttpSetTimeouts(session.0, phase, phase, phase, phase) }
        .map_err(|error| format!("WinHttpSetTimeouts: {error}"))?;
    let host = wide("127.0.0.1");
    // SAFETY: a live session and a NUL-terminated literal host.
    let connection = opened(
        unsafe { WinHttpConnect(session.0, PCWSTR(host.as_ptr()), port, 0) },
        "WinHttpConnect",
    )?;
    let verb = wide("GET");
    let object = wide(path);
    // SAFETY: a live connection; NUL-terminated verb and path; no referrer, no
    // accept types, no flags (plain HTTP to loopback).
    let request = opened(
        unsafe {
            WinHttpOpenRequest(
                connection.0,
                PCWSTR(verb.as_ptr()),
                PCWSTR(object.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_OPEN_REQUEST_FLAGS(0),
            )
        },
        "WinHttpOpenRequest",
    )?;
    let no_redirects = WINHTTP_DISABLE_REDIRECTS.to_ne_bytes();
    // SAFETY: a live request; the option's value is a DWORD.
    unsafe {
        WinHttpSetOption(
            Some(request.0.cast_const()),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&no_redirects),
        )
    }
    .map_err(|error| format!("WinHttpSetOption(no redirects): {error}"))?;
    if upgrade {
        // SAFETY: a live request; the upgrade option takes no value.
        unsafe {
            WinHttpSetOption(
                Some(request.0.cast_const()),
                WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET,
                None,
            )
        }
        .map_err(|error| format!("WinHttpSetOption(upgrade): {error}"))?;
    }
    // SAFETY: a live request with no headers and no body.
    unsafe { WinHttpSendRequest(request.0, None, None, 0, 0, 0) }
        .map_err(|error| format!("WinHttpSendRequest: {error}"))?;
    // SAFETY: as above.
    unsafe { WinHttpReceiveResponse(request.0, std::ptr::null_mut()) }
        .map_err(|error| format!("WinHttpReceiveResponse: {error}"))?;
    Ok((session, connection, request))
}

fn status_of(request: &Internet) -> Result<u32, String> {
    let mut status = 0u32;
    let mut size = 4u32;
    // SAFETY: a live request whose response arrived; a DWORD out parameter.
    unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &raw mut size,
            std::ptr::null_mut(),
        )
    }
    .map_err(|error| format!("WinHttpQueryHeaders: {error}"))?;
    Ok(status)
}

/// **`GET http://127.0.0.1:<port><path>`**: the body of a `200`, up to `ceiling`
/// bytes, as text.
///
/// # Errors
///
/// Any other status, a body over the ceiling or not text, or the stack's refusal.
pub fn loopback_get(
    _worker: &WorkerCtx,
    port: u16,
    path: &str,
    ceiling: usize,
) -> Result<String, String> {
    let (_session, _connection, request) = loopback_request(port, path, false)?;
    let status = status_of(&request)?;
    if status != 200 {
        return Err(format!("the endpoint answered {status}"));
    }
    let mut body = Vec::new();
    loop {
        let mut available = 0u32;
        // SAFETY: a live request; a DWORD out parameter.
        unsafe { WinHttpQueryDataAvailable(request.0, &raw mut available) }
            .map_err(|error| format!("WinHttpQueryDataAvailable: {error}"))?;
        if available == 0 {
            break;
        }
        if body.len() + available as usize > ceiling {
            return Err(format!("an answer over {ceiling} bytes"));
        }
        let mut chunk = vec![0u8; available as usize];
        let mut read = 0u32;
        // SAFETY: a live request and a buffer of `available` bytes.
        unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                available,
                &raw mut read,
            )
        }
        .map_err(|error| format!("WinHttpReadData: {error}"))?;
        chunk.truncate(read as usize);
        body.extend_from_slice(&chunk);
    }
    String::from_utf8(body).map_err(|_| "an answer that is not text".to_owned())
}

/// **A WebSocket to `ws://127.0.0.1:<port><path>`**, carrying no `Origin` (the
/// browser lets in only a connection with none, S-1).
///
/// It holds the session and the connection it was made on for as long as it lives
/// (fields drop in order: the WebSocket first), as WinHTTP's WebSocket sample
/// does. Its receive waits for the next message with no bound of its own: an
/// idle connection received a message sent 40 s after the upgrade (measured on
/// the build box, 2026-12-04), so an idle browser is not taken as lost.
pub struct LoopbackSocket {
    socket: Internet,
    _connection: Internet,
    _session: Internet,
}

impl LoopbackSocket {
    /// Upgrade a loopback request to a WebSocket.
    ///
    /// # Errors
    ///
    /// A refused upgrade or the stack's refusal.
    pub fn connect(_worker: &WorkerCtx, port: u16, path: &str) -> Result<Self, String> {
        let (session, connection, request) = loopback_request(port, path, true)?;
        let status = status_of(&request)?;
        if status != 101 {
            return Err(format!("the endpoint answered the upgrade with {status}"));
        }
        // SAFETY: a live request whose upgrade was answered 101.
        let socket = opened(
            unsafe { WinHttpWebSocketCompleteUpgrade(request.0, None) },
            "WinHttpWebSocketCompleteUpgrade",
        )?;
        Ok(Self {
            socket,
            _connection: connection,
            _session: session,
        })
    }

    /// Send one text message.
    ///
    /// # Errors
    ///
    /// The stack's refusal.
    pub fn send(&self, text: &str) -> Result<(), String> {
        // SAFETY: a live WebSocket handle and a buffer of `text.len()` bytes.
        let status = unsafe {
            WinHttpWebSocketSend(
                self.socket.0.cast_const(),
                WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
                Some(text.as_bytes()),
            )
        };
        if status == 0 {
            Ok(())
        } else {
            Err(format!("WinHttpWebSocketSend: error {status}"))
        }
    }

    /// **The next whole text message**, `Ok(None)` when the far side closed.
    ///
    /// # Errors
    ///
    /// The stack's refusal, a binary message, or one over the ceiling.
    pub fn receive(&self) -> Result<Option<String>, String> {
        let mut message = Vec::new();
        let mut buffer = vec![0u8; 16 * 1024];
        loop {
            let mut read = 0u32;
            let mut kind = WINHTTP_WEB_SOCKET_BUFFER_TYPE::default();
            // SAFETY: a live WebSocket handle and a buffer of its own length.
            let status = unsafe {
                WinHttpWebSocketReceive(
                    self.socket.0.cast_const(),
                    buffer.as_mut_ptr().cast(),
                    u32::try_from(buffer.len()).unwrap_or(u32::MAX),
                    &raw mut read,
                    &raw mut kind,
                )
            };
            if status != 0 {
                return Err(format!("WinHttpWebSocketReceive: error {status}"));
            }
            if kind == WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE {
                return Ok(None);
            }
            if kind != WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE
                && kind != WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE
            {
                return Err("a message that is not text".to_owned());
            }
            message.extend_from_slice(&buffer[..read as usize]);
            if message.len() > MESSAGE_CEILING {
                return Err(format!("a message over {MESSAGE_CEILING} bytes"));
            }
            if kind == WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE {
                return String::from_utf8(message)
                    .map(Some)
                    .map_err(|_| "a message that is not UTF-8".to_owned());
            }
        }
    }

    /// Say goodbye; the far side's answer ends the reader's receive.
    pub fn close(&self) {
        // SAFETY: a live WebSocket handle; no reason bytes.
        let _ = unsafe {
            WinHttpWebSocketClose(
                self.socket.0.cast_const(),
                u16::try_from(WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS.0).unwrap_or(1000),
                None,
                0,
            )
        };
    }
}

// ── The keeper ──────────────────────────────────────────────────────────────

/// **What the window thread tells a keeper.**
#[derive(Debug)]
pub enum KeeperCommand {
    /// The first controller exists and the engine reports this browser process.
    Identify {
        /// `ICoreWebView2::BrowserProcessId`.
        pid: u32,
    },
    /// The environment's close has started: end the whole browser.
    Close,
    /// `BrowserProcessExited` arrived: the folder may go.
    Exited,
    /// Folio's own connection said this (from its reader).
    Message(String),
    /// Folio's own connection ended (from its reader).
    ConnectionLost(String),
}

/// **What a keeper tells the window thread**, each once.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum KeeperReport {
    /// The record is written: the environment may be created.
    RecordWritten,
    /// The record could not be written: the environment is not created.
    RecordRefused(String),
    /// The browser is kept, under this identity.
    Identified(ProcessIdentity),
    /// The browser could not be kept: there will be no endpoint and no kill.
    IdentityRefused(String),
    /// The endpoint answered and Folio's own connection holds the download rule.
    EndpointReady {
        /// The identity it was checked for.
        browser: ProcessIdentity,
        /// The port.
        port: u16,
    },
    /// No endpoint: why.
    EndpointRefused(String),
    /// A download completed before its cancel, and its file was removed (or not).
    DownloadRemoved {
        /// The file.
        path: PathBuf,
        /// `None` when it is gone.
        failed: Option<String>,
    },
    /// Folio's own connection ended while the browser ran: the rule no longer
    /// holds, so the browser is ended (BMI revision (m)).
    ConnectionLost(String),
    /// The browser exited after `Browser.close`, or was ended through its handle.
    BrowserEnded {
        /// Whether the kept handle's termination was needed.
        terminated: bool,
    },
    /// The browser could not be ended: no kept handle, or the termination failed.
    BrowserLeftRunning(String),
    /// The folder and the record are gone.
    Cleaned,
    /// Something is left to the next start, and why.
    CleanupLeft(String),
}

/// **What one keeper is for.**
pub struct KeeperJob {
    /// The record to write first.
    pub record: BlankRecord,
    /// Where it is written.
    pub record_path: PathBuf,
    /// Whether this browser has a debugging endpoint.
    pub endpoint: bool,
    /// The moment Folio asked for the environment, in file time.
    pub asked_at: u64,
}

/// **Start a keeper** on a worker of its own. Its reports arrive on `reports`,
/// each followed by `wake`.
///
/// # Errors
///
/// The thread door's refusal to start the worker.
pub fn spawn_keeper(
    job: KeeperJob,
    reports: Sender<KeeperReport>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<Sender<KeeperCommand>, String> {
    let (commands, inbox) = std::sync::mpsc::channel();
    let own = commands.clone();
    crate::spawn_at_priority(
        "folio-blank-keeper",
        crate::ThreadPriority::BelowNormal,
        move |worker| {
            Keeper {
                job,
                own,
                reports,
                wake,
                browser: None,
                socket: None,
                session: CdpSession::new(),
                identity_asked: false,
                closing: false,
            }
            .run(worker, &inbox);
        },
    )
    .map_err(|error| format!("the Blank browser's keeper could not start: {error}"))?;
    Ok(commands)
}

struct Keeper {
    job: KeeperJob,
    /// A sender into its own inbox, for its reader.
    own: Sender<KeeperCommand>,
    reports: Sender<KeeperReport>,
    wake: Arc<dyn Fn() + Send + Sync>,
    browser: Option<KeptBrowser>,
    socket: Option<Arc<LoopbackSocket>>,
    session: CdpSession,
    /// `Identify` arrived: a browser was started, kept or not.
    identity_asked: bool,
    closing: bool,
}

impl Keeper {
    fn report(&self, report: KeeperReport) {
        let _ = self.reports.send(report);
        (self.wake)();
    }

    /// **The keeper's door**: the record first, then every command until the
    /// browser's folder is gone or the window thread lets go of it.
    fn run(mut self, worker: &WorkerCtx, inbox: &Receiver<KeeperCommand>) {
        match write_record(worker, &self.job.record_path, &self.job.record) {
            Ok(()) => self.report(KeeperReport::RecordWritten),
            Err(why) => {
                self.report(KeeperReport::RecordRefused(why));
                return;
            }
        }
        loop {
            // The window thread let go without an exit (an orderly stop): what is left is
            // the next start's, through the record.
            let Ok(command) = inbox.recv() else {
                return;
            };
            match command {
                KeeperCommand::Identify { pid } => self.identify(worker, pid, inbox),
                // Past the opening, an answer to it is late and changes nothing.
                KeeperCommand::Message(text) => {
                    let _ = self.told(worker, &text);
                }
                KeeperCommand::ConnectionLost(why) => self.lost(why),
                KeeperCommand::Close => self.close(worker),
                KeeperCommand::Exited => {
                    self.clean(worker);
                    return;
                }
            }
        }
    }

    fn identify(&mut self, worker: &WorkerCtx, pid: u32, inbox: &Receiver<KeeperCommand>) {
        if self.identity_asked || self.closing {
            return;
        }
        self.identity_asked = true;
        let kept = match KeptBrowser::open(worker, pid, self.job.asked_at) {
            Ok(kept) => kept,
            Err(why) => {
                self.report(KeeperReport::IdentityRefused(why));
                return;
            }
        };
        let identity = kept.identity();
        self.browser = Some(kept);
        let mut record = self.job.record.clone();
        record.browser = Some(identity);
        if let Err(why) = write_record(worker, &self.job.record_path, &record) {
            self.report(KeeperReport::IdentityRefused(format!(
                "the cleanup record could not name the browser: {why}"
            )));
            return;
        }
        self.job.record = record;
        self.report(KeeperReport::Identified(identity));
        if self.job.endpoint {
            match self.open_endpoint(worker, inbox) {
                Ok(port) => self.report(KeeperReport::EndpointReady {
                    browser: identity,
                    port,
                }),
                Err(why) => self.report(KeeperReport::EndpointRefused(why)),
            }
        }
    }

    /// **Read the port, check it, open Folio's own connection with the download
    /// rule, and only then answer the port** (BMI §3; rule A).
    fn open_endpoint(
        &mut self,
        worker: &WorkerCtx,
        inbox: &Receiver<KeeperCommand>,
    ) -> Result<u16, String> {
        let file = read_port_file(worker, &self.job.record.folder)?;
        let answer = loopback_get(
            worker,
            file.port,
            "/json/version",
            crate::VERSION_ANSWER_CEILING,
        )?;
        version_answer_matches(&answer, &file)?;
        let socket = Arc::new(LoopbackSocket::connect(
            worker,
            file.port,
            &file.browser_path,
        )?);
        let reader = Arc::clone(&socket);
        let into = self.own.clone();
        crate::spawn_at_priority(
            "folio-blank-cdp-reader",
            crate::ThreadPriority::BelowNormal,
            move |_| {
                read_connection(&reader, &into);
            },
        )
        .map_err(|error| format!("the connection's reader could not start: {error}"))?;
        socket.send(&CdpSession::open_message())?;
        self.socket = Some(socket);
        let deadline = Instant::now() + LOOPBACK_BOUND;
        while !self.session.is_open() {
            let left = deadline.saturating_duration_since(Instant::now());
            match inbox.recv_timeout(left) {
                Ok(KeeperCommand::Message(text)) => {
                    if let Some(refused) = self.told(worker, &text) {
                        return Err(refused);
                    }
                }
                Ok(KeeperCommand::ConnectionLost(why)) => return Err(why),
                Ok(KeeperCommand::Close) => {
                    self.close(worker);
                    return Err("the pane closed before its endpoint was ready".to_owned());
                }
                Ok(KeeperCommand::Identify { .. }) => {}
                Ok(KeeperCommand::Exited) => {
                    self.clean(worker);
                    return Err("the browser exited before its endpoint was ready".to_owned());
                }
                Err(_) => return Err("Folio's own connection was not answered in time".to_owned()),
            }
        }
        Ok(file.port)
    }

    /// One message of Folio's own connection; answers a refusal of the opening.
    fn told(&mut self, worker: &WorkerCtx, text: &str) -> Option<String> {
        let actions = match self.session.on_message(text) {
            Ok(actions) => actions,
            Err(why) => {
                self.lost(format!("an unreadable message: {why}"));
                return None;
            }
        };
        let mut refused = None;
        for action in actions {
            match action {
                CdpAction::Send(message) => {
                    if let Some(socket) = &self.socket
                        && let Err(why) = socket.send(&message)
                    {
                        self.lost(why);
                    }
                }
                CdpAction::Opened => {}
                CdpAction::OpenRefused(why) => refused = Some(why),
                CdpAction::RemoveCompleted(path) => {
                    let failed = remove_download(worker, &path).err();
                    self.report(KeeperReport::DownloadRemoved { path, failed });
                }
            }
        }
        refused
    }

    fn lost(&mut self, why: String) {
        self.socket = None;
        if !self.closing && self.session.is_open() {
            self.report(KeeperReport::ConnectionLost(why));
        }
    }

    /// **End the whole browser**: `Browser.close`, then the kept handle past the
    /// bound. Idempotent.
    fn close(&mut self, worker: &WorkerCtx) {
        if self.closing {
            return;
        }
        self.closing = true;
        if let Some(socket) = &self.socket {
            let _ = socket.send(&self.session.close_message());
        }
        let Some(browser) = &self.browser else {
            // No controller was ever made, so no browser was started (S-1): nothing to end.
            // A browser that started and could not be kept is said so.
            if self.identity_asked {
                self.report(KeeperReport::BrowserLeftRunning(
                    "the browser was never kept, so it is not ended".to_owned(),
                ));
            }
            return;
        };
        if browser.exited_within(worker, BROWSER_CLOSE_BOUND) {
            self.report(KeeperReport::BrowserEnded { terminated: false });
            return;
        }
        match browser.terminate() {
            Ok(()) => self.report(KeeperReport::BrowserEnded { terminated: true }),
            Err(why) => self.report(KeeperReport::BrowserLeftRunning(why)),
        }
    }

    /// **The browser has exited**: its connection and handle go, then the folder,
    /// retried, then the record — last.
    fn clean(&mut self, worker: &WorkerCtx) {
        if let Some(socket) = self.socket.take() {
            socket.close();
        }
        self.browser = None;
        let folder = self.job.record.folder.clone();
        let mut deleted = Err(String::new());
        for attempt in 0..crate::FOLDER_DELETION_TRIES {
            if attempt > 0 {
                crate::wait::sleep_within(worker, DELETION_PAUSE);
            }
            deleted = delete_folder(&folder);
            if deleted.is_ok() {
                break;
            }
        }
        if let Err(why) = deleted {
            self.report(KeeperReport::CleanupLeft(format!(
                "{} could not be deleted ({why}); the next start deletes it",
                folder.display()
            )));
            return;
        }
        match remove_record(&self.job.record_path) {
            Ok(()) => self.report(KeeperReport::Cleaned),
            Err(why) => self.report(KeeperReport::CleanupLeft(why)),
        }
    }
}

/// The reader of Folio's own connection: every message into the keeper's inbox,
/// then the end.
fn read_connection(socket: &LoopbackSocket, into: &Sender<KeeperCommand>) {
    loop {
        match socket.receive() {
            Ok(Some(text)) => {
                if into.send(KeeperCommand::Message(text)).is_err() {
                    return;
                }
            }
            Ok(None) => {
                let _ = into.send(KeeperCommand::ConnectionLost(
                    "the browser closed Folio's connection".to_owned(),
                ));
                return;
            }
            Err(why) => {
                let _ = into.send(KeeperCommand::ConnectionLost(why));
                return;
            }
        }
    }
}

/// **The port file, once it is there**, bounded by [`PORT_FILE_PATIENCE`].
fn read_port_file(worker: &WorkerCtx, folder: &Path) -> Result<PortFile, String> {
    let path = devtools_port_file(folder);
    let deadline = Instant::now() + PORT_FILE_PATIENCE;
    loop {
        match crate::file_reads::read(crate::file_reads::Lane::Other, &path) {
            Ok(bytes) if bytes.len() <= crate::PORT_FILE_CEILING => {
                let text = String::from_utf8(bytes)
                    .map_err(|_| "a port file that is not text".to_owned())?;
                // A file still being written has one line: looked at again.
                match PortFile::parse(&text) {
                    Ok(file) => return Ok(file),
                    Err(why) if Instant::now() >= deadline => return Err(why),
                    Err(_) => {}
                }
            }
            Ok(bytes) => return Err(format!("a port file of {} bytes", bytes.len())),
            Err(error) if Instant::now() >= deadline => {
                return Err(format!("{}: {error}", path.display()));
            }
            Err(_) => {}
        }
        crate::wait::sleep_within(worker, PORT_FILE_LOOK);
    }
}

fn write_record(_worker: &WorkerCtx, path: &Path, record: &BlankRecord) -> Result<(), String> {
    let text = record.to_text()?;
    let staged = path.with_extension("record-new");
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    std::fs::write(&staged, text).map_err(|error| format!("{}: {error}", staged.display()))?;
    std::fs::rename(&staged, path).map_err(|error| format!("{}: {error}", path.display()))
}

fn remove_record(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn delete_folder(folder: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(folder) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

fn remove_download(_worker: &WorkerCtx, path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

// ── The next start's sweep ──────────────────────────────────────────────────

/// Every record file under `root`, and its text or why it could not be read.
fn read_records(_worker: &WorkerCtx, root: &Path) -> Vec<(PathBuf, Result<String, String>)> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    let mut records: Vec<(PathBuf, Result<String, String>)> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "record")
        })
        .map(|path| {
            let text = crate::file_reads::read_to_string(crate::file_reads::Lane::Other, &path)
                .map_err(|error| error.to_string());
            (path, text)
        })
        .collect();
    records.sort_by(|a, b| a.0.cmp(&b.0));
    records
}

/// **The sweep's machine on Windows**: the records under one root, the processes
/// by identity, the folders.
struct WindowsSweep<'a> {
    root: &'a Path,
}

impl BlankSweepMachine for WindowsSweep<'_> {
    fn records(&mut self, worker: &WorkerCtx) -> Vec<(PathBuf, Result<String, String>)> {
        read_records(worker, self.root)
    }

    fn instance_running(&mut self, worker: &WorkerCtx, folio: ProcessIdentity) -> bool {
        KeptBrowser::opened(folio.pid).is_ok_and(|process| {
            process.identity().created == folio.created
                && !process.exited_within(worker, Duration::ZERO)
        })
    }

    fn end_browser(&mut self, worker: &WorkerCtx, browser: ProcessIdentity) -> BrowserEnd {
        let Ok(process) = KeptBrowser::opened(browser.pid) else {
            return BrowserEnd::NotRunning;
        };
        let same = process.identity().created == browser.created
            && image(process.raw()).is_ok_and(|image| {
                is_the_browser(&image, process.identity().created, browser.created)
            });
        if !same || process.exited_within(worker, Duration::ZERO) {
            return BrowserEnd::NotRunning;
        }
        if let Err(why) = process.terminate() {
            return BrowserEnd::StillRunning(why);
        }
        if process.exited_within(worker, SWEEP_EXIT_BOUND) {
            BrowserEnd::Ended
        } else {
            BrowserEnd::StillRunning(format!(
                "process {} did not exit after it was ended",
                browser.pid
            ))
        }
    }

    fn delete_folder(&mut self, worker: &WorkerCtx, folder: &Path) -> Result<(), String> {
        let result = delete_folder(folder);
        if result.is_err() {
            crate::wait::sleep_within(worker, DELETION_PAUSE);
        }
        result
    }

    fn remove_record(&mut self, record: &Path) -> Result<(), String> {
        remove_record(record)
    }
}

/// **The next start's cleanup of the Blank browsers a Folio that died left
/// behind** — every record under `root`, and nothing a record does not name
/// ([`crate::sweep_blank_records`]). On a worker: it may end a process and delete
/// folders.
pub fn sweep_blank_browsers(worker: &WorkerCtx, root: &Path) -> SweepReport {
    crate::sweep_blank_records(worker, &mut WindowsSweep { root }, root)
}

// ── The registry's policies ─────────────────────────────────────────────────

/// This process's explicit Application User Model ID, when it set one. Folio sets
/// none today; the policy lookup still asks, so a later one is honoured.
fn explicit_app_user_model_id() -> Option<String> {
    // SAFETY: no argument; on success the string is the shell's allocation, freed
    // below with the matching `CoTaskMemFree`.
    let id =
        unsafe { windows::Win32::UI::Shell::GetCurrentProcessExplicitAppUserModelID() }.ok()?;
    // SAFETY: a NUL-terminated string the call just returned.
    let text = unsafe { id.to_string() }.ok();
    // SAFETY: the shell allocated it with `CoTaskMemAlloc`; freed once.
    unsafe { windows::Win32::System::Com::CoTaskMemFree(Some(id.0.cast_const().cast())) };
    text.filter(|text| !text.is_empty())
}

/// Whether `value` exists under `key` of `root`, whatever its type.
fn policy_value_present(
    root: windows::Win32::System::Registry::HKEY,
    key: &str,
    value: &str,
) -> bool {
    use windows::Win32::Foundation::ERROR_SUCCESS;
    use windows::Win32::System::Registry::{RRF_RT_ANY, RegGetValueW};
    let key = wide(key);
    let value = wide(value);
    let mut size = 0u32;
    // SAFETY: live, NUL-terminated key and value names; a null buffer asks only for
    // the size.
    let status = unsafe {
        RegGetValueW(
            root,
            PCWSTR(key.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_ANY,
            None,
            None,
            Some(&raw mut size),
        )
    };
    status == ERROR_SUCCESS
}

/// **The WebView2 policy values set for this program** (BMI §3): each policy under
/// `HKLM` then `HKCU`, under the program's Application User Model ID, its
/// executable's name, then `*` where the policy allows it. Read, never changed.
#[must_use]
pub fn read_webview2_policies() -> PolicyFindings {
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let aumid = explicit_app_user_model_id();
    let executable = std::env::current_exe().ok().and_then(|path| {
        path.file_name()
            .map(|name| name.to_string_lossy().into_owned())
    });
    let mut found = Vec::new();
    for policy in WEBVIEW2_POLICIES {
        let key = policy.key();
        for (root, hkey) in [
            (PolicyRoot::Machine, HKEY_LOCAL_MACHINE),
            (PolicyRoot::User, HKEY_CURRENT_USER),
        ] {
            if let Some(value_name) =
                policy_value_names(policy, aumid.as_deref(), executable.as_deref())
                    .into_iter()
                    .find(|name| policy_value_present(hkey, &key, name))
            {
                found.push(PolicyFinding {
                    policy,
                    root,
                    value_name,
                });
            }
        }
    }
    PolicyFindings(found)
}

#[cfg(test)]
#[path = "blank_keeper_tests.rs"]
mod tests;
