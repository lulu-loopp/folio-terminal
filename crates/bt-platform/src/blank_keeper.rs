//! **The Windows arm of a Blank browser's keeper: the kept process handle, the
//! loopback HTTP and WebSocket, the opener, the reader and the writer of Folio's
//! own connection, the disk, and the next start's sweep** (0.5.0 ticket 6,
//! contract C4; `docs/plans/design/browser-multi-instance-2026-11-30.md`, BMI, §3,
//! §8).
//!
//! The keeper's rule is [`crate::Keeper`]'s, portable and tested with stand-ins;
//! this module supplies its effects ([`crate::KeeperEffects`],
//! [`crate::KeptProcess`]). Everything here that waits — the file system, a socket,
//! a process's exit — runs on the keeper's worker or on a thread of its own (the
//! opener, the reader, the writer), started through the thread door, never on the
//! window thread that pumps COM messages (BMI §8). The one call the window thread
//! makes here is [`KeptBrowser::open`], in the controller's completion, which opens
//! and checks a process and waits on nothing. The window thread's half — the
//! environment's COM reference and its `BrowserProcessExited` subscription — is
//! `webview.rs`'s; the two speak through [`crate::KeeperCommand`] and
//! [`crate::KeeperReport`], the window thread through a [`KeeperHandle`].

use std::ffi::c_void;
use std::os::windows::ffi::OsStringExt as _;
use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER, FILETIME, HANDLE, STILL_ACTIVE, WAIT_OBJECT_0,
};
use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_NO_PROXY, WINHTTP_DISABLE_REDIRECTS, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_OPTION_UPGRADE_TO_WEB_SOCKET,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WINHTTP_WEB_SOCKET_BUFFER_TYPE,
    WINHTTP_WEB_SOCKET_CLOSE_BUFFER_TYPE, WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS,
    WINHTTP_WEB_SOCKET_UTF8_FRAGMENT_BUFFER_TYPE, WINHTTP_WEB_SOCKET_UTF8_MESSAGE_BUFFER_TYPE,
    WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
    WinHttpSetOption, WinHttpSetTimeouts, WinHttpWebSocketCompleteUpgrade, WinHttpWebSocketReceive,
    WinHttpWebSocketSend, WinHttpWebSocketShutdown,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::admission::WorkerCtx;
use crate::{
    BlankRecord, BlankSweepMachine, BrowserEnd, EnderCommand, FolderKey, Keeper, KeeperCommand,
    KeeperEffects, KeeperJob, KeeperNext, KeeperReport, KeptProcess, PolicyFinding, PolicyFindings,
    PolicyRoot, PortFile, ProcessIdentity, SweepLiveness, SweepReport, TerminationRefused,
    WEBVIEW2_POLICIES, devtools_port_file, end_by_deadline, is_the_browser, policy_value_names,
    refusal_stands, version_answer_matches,
};

/// How long a loopback request, the WebSocket's upgrade or one send may take.
pub const LOOPBACK_BOUND: Duration = Duration::from_secs(2);

/// How long the port file is waited for after the first controller exists, and how
/// often it is looked at in that time (the file appears while that controller is
/// being made, S-1).
pub const PORT_FILE_PATIENCE: Duration = Duration::from_secs(3);
const PORT_FILE_LOOK: Duration = Duration::from_millis(50);

/// How long the sweep waits for a recorded browser it ended to exit.
const SWEEP_EXIT_BOUND: Duration = Duration::from_secs(5);

/// The pause between two tries of a folder's deletion by the sweep.
const DELETION_PAUSE: Duration = crate::DELETION_PAUSE;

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

/// Open the process `pid` with `rights`; on success the handle is owned once.
fn open_process(
    pid: u32,
    rights: windows::Win32::System::Threading::PROCESS_ACCESS_RIGHTS,
) -> windows::core::Result<OwnedHandle> {
    // SAFETY: a plain open by id; on success the handle is moved into an
    // `OwnedHandle`, which closes it once.
    let handle = unsafe { OpenProcess(rights, false, pid) }?;
    // SAFETY: `handle` was just returned open and nothing else owns it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

impl KeptBrowser {
    /// **Open the browser the engine has just named by `pid`**, and keep it only if
    /// its image is the runtime's browser and it was created no earlier than
    /// `asked_at` (the moment Folio asked for its environment). A process that
    /// fails either is not kept, so it is never ended.
    ///
    /// Called by the window thread **in the controller's own completion** (Codex
    /// review of the branch, item 2): the engine has just answered with a
    /// controller of that browser, and the number is opened before the thread does
    /// anything else, so the handle — from then on the only way Folio names the
    /// browser — is taken at the earliest moment the engine's word exists. It opens
    /// and reads; it waits on nothing.
    ///
    /// # Errors
    ///
    /// Why the process is not the browser, or could not be opened.
    pub fn open(pid: u32, asked_at: u64) -> Result<Self, String> {
        let kept = Self::opened(pid)?;
        let image = image(kept.raw())?;
        if !is_the_browser(&image, kept.identity.created, asked_at) {
            return Err(format!(
                "process {pid} ({}) is not the browser this environment started",
                image.display()
            ));
        }
        Ok(kept)
    }

    /// **Open the process `pid` without asking what it is**, with the rights a kept
    /// browser needs (read its times and image, wait on it, end it).
    pub(crate) fn opened(pid: u32) -> Result<Self, String> {
        let handle = open_process(
            pid,
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE | PROCESS_TERMINATE,
        )
        .map_err(|error| format!("OpenProcess({pid}): {error}"))?;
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

    /// **Send the WebSocket's close, and nothing after it**; the far side's answer
    /// ends the reader's receive. Called by the writer, the one thread that sends,
    /// so it is never beside another send; WinHTTP lets it run beside a receive,
    /// which `WinHttpWebSocketClose` may not (Codex review of the branch, item 8).
    /// The handles are closed only when the last holder lets go of the socket.
    pub fn shutdown(&self) {
        // SAFETY: a live WebSocket handle; no reason bytes.
        let _ = unsafe {
            WinHttpWebSocketShutdown(
                self.socket.0.cast_const(),
                u16::try_from(WINHTTP_WEB_SOCKET_SUCCESS_CLOSE_STATUS.0).unwrap_or(1000),
                None,
                0,
            )
        };
    }
}

// ── The keeper's Windows effects ────────────────────────────────────────────

impl KeptProcess for KeptBrowser {
    fn identity(&self) -> ProcessIdentity {
        self.identity
    }

    fn exited_by(&self, worker: &WorkerCtx, deadline: Instant) -> bool {
        self.exited_within(worker, deadline.saturating_duration_since(Instant::now()))
    }

    fn terminate(&self) -> Result<(), TerminationRefused> {
        // SAFETY: the kept handle is live and has terminate rights.
        unsafe { TerminateProcess(self.raw(), 1) }.map_err(|error| {
            let why = format!("TerminateProcess: {error}");
            if error.code() == ERROR_ACCESS_DENIED.to_hresult() {
                TerminationRefused::AccessDenied(why)
            } else {
                TerminationRefused::Other(why)
            }
        })
    }

    fn ending_or_ended(&self, worker: &WorkerCtx) -> bool {
        if self.exited_within(worker, Duration::ZERO) {
            return true;
        }
        let mut code = 0u32;
        // SAFETY: the kept handle is live and has query rights; `code` is
        // writable for the call.
        let read: windows::core::Result<()> =
            unsafe { GetExitCodeProcess(self.raw(), &raw mut code) };
        read.is_ok() && code != i32::cast_unsigned(STILL_ACTIVE.0)
    }
}

/// **The window thread's side of one keeper and its ender**: the commands it
/// sends, and — when it lets go of the keeper without the browser's exit (an
/// orderly stop, a probe's teardown) — the explicit [`KeeperCommand::Abandon`] that
/// ends it (Codex review of the branch, item 8): the keeper's own helpers hold
/// senders into its inbox, so the inbox closing is never what ends it. The ender's
/// inbox has one sender, this one, so the ender ends when it is let go of.
pub struct KeeperHandle {
    commands: Sender<KeeperCommand>,
    ender: Sender<EnderCommand<KeptBrowser>>,
}

impl KeeperHandle {
    /// Tell the keeper `command` — a close also to the ender, straight, so nothing
    /// queued on the keeper stands before its deadline (Codex second review of the
    /// branch, item 5); answers whether the keeper was there to hear it.
    pub fn tell(&self, command: KeeperCommand) -> bool {
        if let KeeperCommand::Close { deadline } = command {
            let _ = self.ender.send(EnderCommand::Close { deadline });
        }
        self.commands.send(command).is_ok()
    }

    /// **Hand over the kept browser**: the handle to the ender, which alone ends
    /// it, and its identity to the keeper, which records it. Answers whether the
    /// keeper was there to hear it.
    pub fn keep(&self, browser: KeptBrowser) -> bool {
        let identity = browser.identity();
        let _ = self.ender.send(EnderCommand::Keep(browser));
        self.commands
            .send(KeeperCommand::Identify { browser: identity })
            .is_ok()
    }
}

impl Drop for KeeperHandle {
    fn drop(&mut self) {
        // A keeper that already ended (its folder cleaned) is not there to hear it.
        // Written by its type: the unbounded channel's send, which never waits — not
        // `SyncSender::send`, which may.
        let _ = Sender::send(&self.commands, KeeperCommand::Abandon);
    }
}

/// **Start a keeper and its ender**, each on a worker of its own. Their reports
/// arrive on `reports`, each followed by `wake`.
///
/// # Errors
///
/// The thread door's refusal to start a worker.
pub fn spawn_keeper(
    job: KeeperJob,
    reports: Sender<KeeperReport>,
    wake: Arc<dyn Fn() + Send + Sync>,
) -> Result<KeeperHandle, String> {
    // The ender first: one that could not start leaves no keeper running, and a
    // keeper that could not start lets the ender go with its inbox's one sender.
    let (ender, ender_inbox) = std::sync::mpsc::channel();
    let (ender_reports, ender_wake) = (reports.clone(), Arc::clone(&wake));
    crate::spawn_at_priority(
        "folio-blank-ender",
        crate::ThreadPriority::BelowNormal,
        move |worker| end_by_deadline(worker, &ender_inbox, &ender_reports, &*ender_wake),
    )
    .map_err(|error| format!("the Blank browser's ender could not start: {error}"))?;
    let (commands, inbox) = std::sync::mpsc::channel();
    let into = commands.clone();
    crate::spawn_at_priority(
        "folio-blank-keeper",
        crate::ThreadPriority::BelowNormal,
        move |worker| {
            let effects = WindowsKeeper {
                into,
                opening: None,
                writer: None,
            };
            let _ = Keeper::new(job, effects, reports, wake).run(worker, &inbox);
        },
    )
    .map_err(|error| format!("the Blank browser's keeper could not start: {error}"))?;
    Ok(KeeperHandle { commands, ender })
}

/// An endpoint being opened: the opener's stop, and where it leaves the connection
/// it made.
struct Opening {
    stop: Arc<AtomicBool>,
    made: Arc<Mutex<Option<LoopbackSocket>>>,
}

/// What the writer is told.
enum WriterOrder {
    /// Send one message.
    Send(String),
    /// Send the WebSocket's close and stop: nothing is sent after it.
    Shutdown,
}

/// **The keeper's effects on Windows**: the disk, the opener, the reader and the
/// writer of Folio's own connection, and the clock.
struct WindowsKeeper {
    /// A sender into the keeper's own inbox, for the threads it starts.
    into: Sender<KeeperCommand>,
    opening: Option<Opening>,
    writer: Option<Sender<WriterOrder>>,
}

impl KeeperEffects for WindowsKeeper {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn next(
        &mut self,
        _worker: &WorkerCtx,
        inbox: &Receiver<KeeperCommand>,
        deadline: Option<Instant>,
    ) -> KeeperNext {
        use std::sync::mpsc::RecvTimeoutError;
        match deadline {
            None => inbox
                .recv()
                .map_or(KeeperNext::NobodyLeft, KeeperNext::Command),
            Some(deadline) => {
                match inbox.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                    Ok(command) => KeeperNext::Command(command),
                    Err(RecvTimeoutError::Timeout) => KeeperNext::TimedOut,
                    Err(RecvTimeoutError::Disconnected) => KeeperNext::NobodyLeft,
                }
            }
        }
    }

    fn reserve(
        &mut self,
        worker: &WorkerCtx,
        path: &Path,
        record: &BlankRecord,
        beside: &[PathBuf],
    ) -> Result<(), String> {
        reserve_fresh(worker, path, record, beside, &mut || {}, &|at| {
            std::fs::canonicalize(at)
        })
    }

    fn rewrite_record(
        &mut self,
        worker: &WorkerCtx,
        path: &Path,
        record: &BlankRecord,
    ) -> Result<(), String> {
        write_record(worker, path, record)
    }

    fn start_opening(&mut self, _worker: &WorkerCtx, folder: &Path) -> Result<(), String> {
        let opening = Opening {
            stop: Arc::new(AtomicBool::new(false)),
            made: Arc::new(Mutex::new(None)),
        };
        let (stop, made, into, folder) = (
            Arc::clone(&opening.stop),
            Arc::clone(&opening.made),
            self.into.clone(),
            folder.to_path_buf(),
        );
        crate::spawn_at_priority(
            "folio-blank-endpoint-opener",
            crate::ThreadPriority::BelowNormal,
            move |worker| {
                let result = open_connection(worker, &folder, &stop).map(|(port, socket)| {
                    *made.lock().unwrap_or_else(PoisonError::into_inner) = Some(socket);
                    port
                });
                let _ = into.send(KeeperCommand::Opened(result));
            },
        )
        .map_err(|error| format!("the endpoint's opener could not start: {error}"))?;
        self.opening = Some(opening);
        Ok(())
    }

    fn connect(&mut self, _worker: &WorkerCtx) -> Result<(), String> {
        let socket = self
            .opening
            .take()
            .and_then(|opening| {
                opening
                    .made
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take()
            })
            .ok_or_else(|| "the opener left no connection".to_owned())?;
        // The two threads end on their own (the far side's close, the shutdown); their
        // handles are not joined, so a stalled send never holds the keeper.
        let (writer, _threads) = start_connection(Arc::new(socket), &self.into)?;
        self.writer = Some(writer);
        Ok(())
    }

    fn send(&mut self, text: String) {
        if let Some(writer) = &self.writer {
            // A writer that has stopped said why, through the inbox.
            let _ = writer.send(WriterOrder::Send(text));
        }
    }

    fn disconnect(&mut self, _worker: &WorkerCtx) {
        if let Some(opening) = self.opening.take() {
            // The opener stops at its next look; a connection it already made is
            // closed with the last reference to it, which no reader ever had.
            opening.stop.store(true, Ordering::Release);
        }
        if let Some(writer) = self.writer.take() {
            let _ = writer.send(WriterOrder::Shutdown);
        }
    }

    fn remove_download(&mut self, worker: &WorkerCtx, path: &Path) -> Result<(), String> {
        remove_download(worker, path)
    }

    fn delete_folder(&mut self, _worker: &WorkerCtx, folder: &Path) -> Result<(), String> {
        delete_folder(folder)
    }

    fn pause(&mut self, worker: &WorkerCtx, pause: Duration) {
        crate::wait::sleep_within(worker, pause);
    }

    fn remove_record(&mut self, _worker: &WorkerCtx, path: &Path) -> Result<(), String> {
        remove_record(path)
    }
}

/// **Read the port, check it and open Folio's own connection** — the opener's
/// whole work, off the keeper's thread, looking at `stop` between its steps.
fn open_connection(
    worker: &WorkerCtx,
    folder: &Path,
    stop: &AtomicBool,
) -> Result<(u16, LoopbackSocket), String> {
    let stopped = || {
        if stop.load(Ordering::Acquire) {
            Err("the endpoint's opening was let go of".to_owned())
        } else {
            Ok(())
        }
    };
    let file = read_port_file(worker, folder, stop)?;
    stopped()?;
    let answer = loopback_get(
        worker,
        file.port,
        "/json/version",
        crate::VERSION_ANSWER_CEILING,
    )?;
    version_answer_matches(&answer, &file)?;
    stopped()?;
    let socket = LoopbackSocket::connect(worker, file.port, &file.browser_path)?;
    Ok((file.port, socket))
}

/// **Start the writer and the reader of one connection**; answers the writer's
/// orders and the two threads (writer, reader). Each holds the socket; the socket's handles are closed by whichever lets
/// go of it last, so never while the reader's receive is in flight (WinHTTP allows
/// one send and one receive at once, and no close beside them).
///
/// # Errors
///
/// A thread that could not start.
fn start_connection(
    socket: Arc<LoopbackSocket>,
    into: &Sender<KeeperCommand>,
) -> Result<(Sender<WriterOrder>, [std::thread::JoinHandle<()>; 2]), String> {
    let (orders, inbox) = std::sync::mpsc::channel();
    let (writing, lost) = (Arc::clone(&socket), into.clone());
    let writer = crate::spawn_at_priority(
        "folio-blank-cdp-writer",
        crate::ThreadPriority::BelowNormal,
        move |_| write_connection(&writing, &inbox, &lost),
    )
    .map_err(|error| format!("the connection's writer could not start: {error}"))?;
    let into = into.clone();
    match crate::spawn_at_priority(
        "folio-blank-cdp-reader",
        crate::ThreadPriority::BelowNormal,
        move |_| read_connection(&socket, &into),
    ) {
        Ok(reader) => Ok((orders, [writer, reader])),
        Err(error) => {
            let _ = orders.send(WriterOrder::Shutdown);
            Err(format!("the connection's reader could not start: {error}"))
        }
    }
}

/// The writer of Folio's own connection: each message in order, then the close.
fn write_connection(
    socket: &LoopbackSocket,
    orders: &Receiver<WriterOrder>,
    into: &Sender<KeeperCommand>,
) {
    for order in orders {
        match order {
            WriterOrder::Send(text) => {
                if let Err(why) = socket.send(&text) {
                    let _ = into.send(KeeperCommand::ConnectionLost(why));
                    return;
                }
            }
            WriterOrder::Shutdown => {
                socket.shutdown();
                return;
            }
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

/// **The port file, once it is there**, bounded by [`PORT_FILE_PATIENCE`] and let
/// go of as soon as `stop` is set.
fn read_port_file(
    worker: &WorkerCtx,
    folder: &Path,
    stop: &AtomicBool,
) -> Result<PortFile, String> {
    let path = devtools_port_file(folder);
    let deadline = Instant::now() + PORT_FILE_PATIENCE;
    loop {
        if stop.load(Ordering::Acquire) {
            return Err("the endpoint's opening was let go of".to_owned());
        }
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

/// **Reserve a Blank's folder, then write its record** — the keeper's first step
/// (Codex second review of the branch, item 4), in the one order that is safe to
/// stop anywhere:
///
/// 1. the folder's path is resolved through the file system — its deepest
///    ancestor that exists, by its final path (`final_path`: `std::fs::canonicalize`
///    in the product, a stand-in in the tests) — and so is each of `beside`; one it
///    lies in or around is another profile's folder under another name (a
///    junction, a symbolic link, a short name), and the reservation is refused
///    before anything is made. An ancestor that exists but cannot be resolved
///    refuses it too: its final path, and so what it overlaps, is unknown;
/// 2. the folder is created **where nothing was**: one that is there — left
///    behind, another's, or reached by another name — is not this pane's, and the
///    reservation is refused with nothing written;
/// 3. `between` is called (the tests' stand-in for a process that stops here: a
///    folder no record names, which no sweep ever deletes, and which a later
///    reservation of the same id refuses);
/// 4. the record is created **where none was**: one already there is another
///    owner's cleanup evidence and is never replaced — the reservation is refused,
///    the caller chooses another id, and the empty folder just made is removed.
///
/// # Errors
///
/// Why the folder is not this pane's, or the record could not be written.
pub(crate) fn reserve_fresh(
    worker: &WorkerCtx,
    path: &Path,
    record: &BlankRecord,
    beside: &[PathBuf],
    between: &mut dyn FnMut(),
    final_path: &dyn Fn(&Path) -> std::io::Result<PathBuf>,
) -> Result<(), String> {
    aliased_beside(worker, &record.folder, beside, final_path)?;
    if let Some(root) = path.parent() {
        std::fs::create_dir_all(root).map_err(|error| format!("{}: {error}", root.display()))?;
    }
    std::fs::create_dir(&record.folder).map_err(|error| {
        format!(
            "{} could not be made a fresh folder ({error}), so it is not this pane's",
            record.folder.display()
        )
    })?;
    between();
    write_new_record(worker, path, record).inspect_err(|_| {
        // Empty and this keeper's own, made a moment ago: nothing else is in it.
        let _ = std::fs::remove_dir(&record.folder);
    })
}

/// **Create the record where none was**, whole: an existing record is refused,
/// never replaced. A record this call created and could not finish is removed
/// before the error is answered, so none is left naming a folder about to go.
fn write_new_record(_worker: &WorkerCtx, path: &Path, record: &BlankRecord) -> Result<(), String> {
    use std::io::Write as _;
    let text = record.to_text()?;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| {
            format!(
                "{} could not be created where none was ({error}): a record already there is \
                 another owner's, left as it is; another id is needed",
                path.display()
            )
        })?;
    let written = file
        .write_all(text.as_bytes())
        .and_then(|()| file.sync_all());
    drop(file);
    written.map_err(|error| {
        let _ = std::fs::remove_file(path);
        format!("{}: {error}", path.display())
    })
}

/// **`folder` as the file system names it**: its deepest ancestor that exists,
/// resolved to its final path by `final_path` — junctions, symbolic links and
/// short names seen through (`std::fs::canonicalize` in the product, which is
/// `GetFinalPathNameByHandleW` on the opened directory) — with the components
/// below it that do not exist yet put back. A path none of whose components exist
/// is answered as it was given: nothing there can be another's under another name.
///
/// The walk climbs past a component only when it is confirmed missing: its final
/// path is not found **and** the component itself is not there
/// (`std::fs::symlink_metadata`, which does not follow a link, answers not
/// found). A component that is there — a link whose target is gone, a directory
/// this account may not open — and cannot be resolved is refused (Codex third
/// pass on the branch): answering a spelling above it would let a junction hide
/// another profile's folder.
///
/// # Errors
///
/// The existing component that could not be resolved, and why.
fn resolved_folder(
    _worker: &WorkerCtx,
    folder: &Path,
    final_path: &dyn Fn(&Path) -> std::io::Result<PathBuf>,
) -> Result<PathBuf, String> {
    let mut below = Vec::new();
    let mut at = folder;
    loop {
        let unresolved = match final_path(at) {
            Ok(real) => return Ok(below.iter().rev().fold(real, |path, name| path.join(name))),
            Err(error) => error,
        };
        let missing = unresolved.kind() == std::io::ErrorKind::NotFound
            && std::fs::symlink_metadata(at)
                .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound);
        if !missing {
            return Err(format!(
                "{} is there but could not be resolved through the file system ({unresolved}), \
                 so what it lies in is unknown and it is not this pane's",
                at.display()
            ));
        }
        match (at.parent(), at.file_name()) {
            (Some(parent), Some(name)) => {
                below.push(name.to_owned());
                at = parent;
            }
            _ => return Ok(folder.to_path_buf()),
        }
    }
}

/// **Refuse a Blank folder that lies in or around another profile's** once both
/// are resolved through the file system (Codex second review of the branch, item
/// 4): the map's admission compares spellings, and a Blank root reached through a
/// junction inside an occupied folder spells differently from it.
///
/// # Errors
///
/// The other profile's folder it overlaps, or a folder that cannot be named or
/// resolved.
fn aliased_beside(
    worker: &WorkerCtx,
    folder: &Path,
    beside: &[PathBuf],
    final_path: &dyn Fn(&Path) -> std::io::Result<PathBuf>,
) -> Result<(), String> {
    let mine = FolderKey::of(&resolved_folder(worker, folder, final_path)?)?;
    for other in beside {
        let theirs = FolderKey::of(&resolved_folder(worker, other, final_path)?)?;
        if theirs.overlaps(&mine) {
            return Err(format!(
                "{} is, through the file system, in or around {}, another profile's folder, so \
                 it is not this pane's",
                folder.display(),
                other.display()
            ));
        }
    }
    Ok(())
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

    fn instance(&mut self, worker: &WorkerCtx, folio: ProcessIdentity) -> SweepLiveness {
        observe(worker, folio).0
    }

    fn folder_in_use(&mut self, _worker: &WorkerCtx, folder: &Path) -> SweepLiveness {
        lock_held(folder)
    }

    fn end_browser(&mut self, worker: &WorkerCtx, browser: ProcessIdentity) -> BrowserEnd {
        let watched = match observe(worker, browser) {
            (SweepLiveness::Dead, _) => return BrowserEnd::NotRunning,
            (SweepLiveness::Unknown(why), _) => return BrowserEnd::Unknown(why),
            (SweepLiveness::Alive, watched) => watched.expect("an alive process was opened"),
        };
        match image(HANDLE(watched.as_raw_handle())) {
            Ok(image) if is_the_browser(&image, browser.created, browser.created) => {}
            Ok(image) => {
                return BrowserEnd::Unknown(format!(
                    "process {} has the recorded identity but runs {}",
                    browser.pid,
                    image.display()
                ));
            }
            Err(why) => return BrowserEnd::Unknown(why),
        }
        // The handle held above keeps the number from being reused, so this second
        // open, with the right to end it, is of the same process; it is checked again.
        let process = match KeptBrowser::opened(browser.pid) {
            Ok(process) if process.identity() == browser => process,
            Ok(_) => return BrowserEnd::Unknown("the process changed while held".to_owned()),
            Err(why) => {
                return BrowserEnd::StillRunning(format!("it could not be ended: {why}"));
            }
        };
        if let Err(refused) = process.terminate()
            && let Some(why) = refusal_stands(worker, &process, refused)
        {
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

/// **Whether the process `who` names still runs**, asked with the least rights that
/// answer it — to read its creation time and to wait on it (Codex review of the
/// branch, item 3) — and the handle, when it runs. No process with that id, or one
/// created at another time, is the recorded one gone; any other failure to look
/// is not known, never dead.
fn observe(worker: &WorkerCtx, who: ProcessIdentity) -> (SweepLiveness, Option<OwnedHandle>) {
    let handle = match open_process(
        who.pid,
        PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
    ) {
        Ok(handle) => handle,
        Err(error) if error.code() == ERROR_INVALID_PARAMETER.to_hresult() => {
            return (SweepLiveness::Dead, None);
        }
        Err(error) => {
            return (
                SweepLiveness::Unknown(format!("OpenProcess({}): {error}", who.pid)),
                None,
            );
        }
    };
    let raw = HANDLE(handle.as_raw_handle());
    match creation_time(raw) {
        Err(why) => (SweepLiveness::Unknown(why), None),
        Ok(created) if created != who.created => (SweepLiveness::Dead, None),
        Ok(_) => {
            let watched = KeptBrowser {
                handle,
                identity: who,
            };
            if watched.exited_within(worker, Duration::ZERO) {
                (SweepLiveness::Dead, None)
            } else {
                (SweepLiveness::Alive, Some(watched.handle))
            }
        }
    }
}

/// **Whether a browser still runs on `folder`**: Chromium keeps
/// `<folder>\EBWebView\lockfile` open for writing, shared for reading only and
/// deleted on close, while it runs (its process singleton on Windows). Opened here
/// sharing nothing: a sharing violation is a browser holding it; no file is none;
/// a file opened is one nobody holds.
pub(crate) fn lock_held(folder: &Path) -> SweepLiveness {
    use std::os::windows::fs::OpenOptionsExt as _;
    const ERROR_SHARING_VIOLATION: i32 = 32;
    let lock = folder.join("EBWebView").join("lockfile");
    match std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&lock)
    {
        Ok(_) => SweepLiveness::Dead,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => SweepLiveness::Dead,
        Err(error) if error.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => SweepLiveness::Alive,
        Err(error) => SweepLiveness::Unknown(format!("{}: {error}", lock.display())),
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
