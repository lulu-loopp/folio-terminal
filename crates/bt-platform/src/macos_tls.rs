//! **The TLS socket on macOS: Network.framework** — the arm of [`crate::tls`] a Mac
//! build compiles.
//!
//! Network.framework owns its socket: a connection is an endpoint and a protocol
//! stack, and the bytes this file sees are the ones above the top of the stack. Its
//! C interface is bound here by `extern` blocks (no crate in the lock file binds it),
//! its callbacks are blocks (`block2`, already a dependency), and every callback runs
//! on a serial dispatch queue this file makes and hands its answer to the calling
//! thread through one mutex and one condition variable, which the caller waits on
//! with the deadline of the phase.
//!
//! # The stack, and the upgrade
//!
//! The stack is TLS over **a framer of this file's own** over TCP. Network.framework
//! has no `STARTTLS`; a framer below TLS is how one is made: TLS does not start until
//! the framer below it says it is ready, so until then the framer carries the
//! plaintext dialogue itself (what arrives is parsed into this file's buffer, what the
//! dialogue writes is written below), and when the dialogue is done the framer
//! passes everything through and marks itself ready — and the handshake begins on the
//! same TCP connection. For implicit TLS the framer passes through from its start.
//! Either way its start is the moment TCP is connected, which is how a failure is
//! told apart as one of connecting or one of the handshake.
//!
//! The last thing the framer does before it passes through is look at what it holds:
//! a byte the server sent after the dialogue is a server that spoke out of turn, and
//! the framer fails the connection rather than let TLS start
//! ([`TlsError::PlaintextBeforeHandshake`]).
//!
//! # The certificate check
//!
//! The TLS options carry a verify block, so the verdict is this file's to hand back —
//! and it is the system's: the `SecTrust` Network.framework built from the server's
//! chain, given `SecPolicyCreateSSL` for the host's name, evaluated by
//! `SecTrustEvaluateWithError`, which is what Network.framework's own default check
//! is. A refusal keeps the `CFError`'s description as its reason. The only other
//! trust is a test's ([`TlsTrust::TestRoot`]): the same evaluation, with the test root
//! as the only anchor.
//!
//! # The end of a stream
//!
//! A receive answers `is_complete` with the final context when the stream has ended,
//! and Network.framework answers it the same way after the peer's `close_notify` and
//! after a peer that closed TCP with no alert at all (measured on macOS 26 against
//! the loopback server, 2026-12-03: both are zero bytes, complete, final, no error).
//! Nothing above the TLS layer can tell the two apart — under TLS 1.3 the alert is
//! encrypted, so not even the framer below sees which it was — so this arm reads both
//! as the end of the stream, and [`crate::tls`] says so in its contract.
//!
//! # Direct
//!
//! `nw_parameters_set_prefer_no_proxy`: the connection does not go through a proxy
//! the system is configured with.

use std::collections::VecDeque;
use std::ffi::{CString, c_char, c_void};
use std::ptr::{NonNull, null_mut};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use block2::{Block, RcBlock};
use objc2::runtime::Bool;

use super::{PLAINTEXT_CEILING, TlsDeadline, TlsError, TlsPeer, TlsPhase, TlsTimeouts, TlsTrust};
use crate::admission::WorkerCtx;

// ── the C interface ─────────────────────────────────────────────────────────

/// Every Network.framework and `sec_protocol` object, and a dispatch object: an
/// opaque, reference-counted pointer.
type Object = *mut c_void;
/// A Core Foundation object.
type CfObject = *const c_void;

/// `nw_connection_state_t`.
const STATE_WAITING: i32 = 1;
const STATE_READY: i32 = 3;
const STATE_FAILED: i32 = 4;
const STATE_CANCELLED: i32 = 5;

/// `nw_error_domain_t`.
const DOMAIN_POSIX: i32 = 1;
const DOMAIN_DNS: i32 = 2;
const DOMAIN_TLS: i32 = 3;

/// `nw_framer_start_result_t`.
const FRAMER_READY: i32 = 1;
const FRAMER_WILL_MARK_READY: i32 = 2;

/// `tls_protocol_version_TLSv12`.
const TLS_1_2: u16 = 0x0303;

/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

/// The POSIX code of a connection that was not answered in time.
const ETIMEDOUT: i32 = 60;
/// The POSIX codes that mean "the peer went away".
const EPIPE: i32 = 32;
const ECONNABORTED: i32 = 53;
const ECONNRESET: i32 = 54;
const ENOTCONN: i32 = 57;
const ENODATA: i32 = 96;
/// What the framer fails the connection with when the server spoke out of turn.
const EPROTO: i32 = 100;

/// Secure Transport's codes for a peer that closed, which Network.framework's TLS
/// domain reports with.
const SSL_CLOSED_GRACEFUL: i32 = -9805;
const SSL_CLOSED_ABORT: i32 = -9806;
const SSL_CLOSED_NO_NOTIFY: i32 = -9816;

type ConfigureBlock = Block<dyn Fn(Object)>;

#[link(name = "Network", kind = "framework")]
unsafe extern "C" {
    static _nw_parameters_configure_protocol_disable: *mut ConfigureBlock;
    static _nw_content_context_default_message: Object;
    static _nw_content_context_final_send: Object;

    fn nw_release(object: Object);
    fn nw_retain(object: Object) -> Object;

    fn nw_endpoint_create_host(host: *const c_char, port: *const c_char) -> Object;
    fn nw_parameters_create_secure_tcp(
        configure_tls: *mut ConfigureBlock,
        configure_tcp: *mut ConfigureBlock,
    ) -> Object;
    fn nw_parameters_set_prefer_no_proxy(parameters: Object, prefer: bool);
    fn nw_parameters_copy_default_protocol_stack(parameters: Object) -> Object;
    fn nw_protocol_stack_prepend_application_protocol(stack: Object, options: Object);
    fn nw_tcp_options_set_connection_timeout(options: Object, seconds: u32);
    fn nw_tls_create_options() -> Object;
    fn nw_tls_copy_sec_protocol_options(options: Object) -> Object;

    fn nw_framer_create_definition(
        identifier: *const c_char,
        flags: u32,
        start: *mut Block<dyn Fn(Object) -> i32>,
    ) -> Object;
    fn nw_framer_create_options(definition: Object) -> Object;
    fn nw_framer_set_input_handler(framer: Object, handler: *mut Block<dyn Fn(Object) -> usize>);
    fn nw_framer_set_output_handler(
        framer: Object,
        handler: *mut Block<dyn Fn(Object, Object, usize, Bool)>,
    );
    fn nw_framer_parse_input(
        framer: Object,
        minimum: usize,
        maximum: usize,
        temporary: *mut u8,
        parse: *mut Block<dyn Fn(*mut u8, usize, Bool) -> usize>,
    ) -> bool;
    fn nw_framer_write_output(framer: Object, bytes: *const u8, length: usize);
    fn nw_framer_write_output_no_copy(framer: Object, length: usize) -> bool;
    fn nw_framer_pass_through_input(framer: Object);
    fn nw_framer_pass_through_output(framer: Object);
    fn nw_framer_mark_ready(framer: Object);
    fn nw_framer_mark_failed_with_error(framer: Object, code: i32);
    fn nw_framer_async(framer: Object, block: *mut Block<dyn Fn()>);

    fn nw_connection_create(endpoint: Object, parameters: Object) -> Object;
    fn nw_connection_set_queue(connection: Object, queue: Object);
    fn nw_connection_set_state_changed_handler(
        connection: Object,
        handler: *mut Block<dyn Fn(i32, Object)>,
    );
    fn nw_connection_start(connection: Object);
    fn nw_connection_cancel(connection: Object);
    fn nw_connection_send(
        connection: Object,
        content: Object,
        context: Object,
        is_complete: bool,
        completion: *mut Block<dyn Fn(Object)>,
    );
    fn nw_connection_receive(
        connection: Object,
        minimum: u32,
        maximum: u32,
        completion: *mut Block<dyn Fn(Object, Object, Bool, Object)>,
    );
    fn nw_content_context_get_is_final(context: Object) -> bool;

    fn nw_error_get_error_domain(error: Object) -> i32;
    fn nw_error_get_error_code(error: Object) -> i32;
    fn nw_error_copy_cf_error(error: Object) -> CfObject;
}

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    fn sec_release(object: Object);
    fn sec_protocol_options_set_min_tls_protocol_version(options: Object, version: u16);
    fn sec_protocol_options_set_tls_server_name(options: Object, name: *const c_char);
    fn sec_protocol_options_set_verify_block(
        options: Object,
        verify: *mut Block<dyn Fn(Object, Object, *mut Block<dyn Fn(Bool)>)>,
        queue: Object,
    );
    fn sec_trust_copy_ref(trust: Object) -> CfObject;

    fn SecPolicyCreateSSL(server: u8, host: CfObject) -> CfObject;
    fn SecTrustSetPolicies(trust: CfObject, policies: CfObject) -> i32;
    fn SecTrustEvaluateWithError(trust: CfObject, error: *mut CfObject) -> bool;
    #[cfg(any(test, feature = "trust-harness"))]
    fn SecTrustSetAnchorCertificates(trust: CfObject, anchors: CfObject) -> i32;
    #[cfg(any(test, feature = "trust-harness"))]
    fn SecTrustSetAnchorCertificatesOnly(trust: CfObject, only: u8) -> i32;
    #[cfg(any(test, feature = "trust-harness"))]
    fn SecCertificateCreateWithData(allocator: CfObject, data: CfObject) -> CfObject;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: CfObject);
    fn CFStringCreateWithBytes(
        allocator: CfObject,
        bytes: *const u8,
        length: isize,
        encoding: u32,
        external: u8,
    ) -> CfObject;
    fn CFStringGetLength(string: CfObject) -> isize;
    fn CFStringGetMaximumSizeForEncoding(length: isize, encoding: u32) -> isize;
    fn CFStringGetCString(string: CfObject, buffer: *mut c_char, size: isize, encoding: u32) -> u8;
    fn CFErrorCopyDescription(error: CfObject) -> CfObject;
    #[cfg(any(test, feature = "trust-harness"))]
    fn CFDataCreate(allocator: CfObject, bytes: *const u8, length: isize) -> CfObject;
    #[cfg(any(test, feature = "trust-harness"))]
    fn CFArrayCreate(
        allocator: CfObject,
        values: *const CfObject,
        count: isize,
        callbacks: *const c_void,
    ) -> CfObject;
    #[cfg(any(test, feature = "trust-harness"))]
    static kCFTypeArrayCallBacks: c_void;
}

unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attributes: Object) -> Object;
    fn dispatch_release(object: Object);
    fn dispatch_data_create(
        buffer: *const c_void,
        size: usize,
        queue: Object,
        destructor: *mut Block<dyn Fn()>,
    ) -> Object;
    fn dispatch_data_apply(
        data: Object,
        applier: *mut Block<dyn Fn(Object, usize, *const c_void, usize) -> Bool>,
    ) -> bool;
}

// ── owned references ────────────────────────────────────────────────────────

/// A Network.framework object this file holds one reference to.
struct Held(Object);

// SAFETY: Network.framework objects are reference-counted and thread-safe to retain,
// release and hand to its own calls from any thread.
unsafe impl Send for Held {}
// SAFETY: as above.
unsafe impl Sync for Held {}

impl Drop for Held {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: one reference, released once.
            unsafe { nw_release(self.0) }
        }
    }
}

/// A Core Foundation object this file created or copied; released on drop.
struct Cf(CfObject);

impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: one reference, released once.
            unsafe { CFRelease(self.0) }
        }
    }
}

/// A serial dispatch queue this file made.
struct Queue(Object);

// SAFETY: dispatch queues are thread-safe objects.
unsafe impl Send for Queue {}
// SAFETY: as above.
unsafe impl Sync for Queue {}

impl Queue {
    fn new(label: &str) -> Self {
        let label = CString::new(label).expect("a queue label has no NUL");
        // SAFETY: a serial queue (no attributes); the label is copied.
        Self(unsafe { dispatch_queue_create(label.as_ptr(), null_mut()) })
    }
}

impl Drop for Queue {
    fn drop(&mut self) {
        // SAFETY: made by `new`, released once; the connection keeps its own
        // reference for as long as it needs the queue.
        unsafe { dispatch_release(self.0) }
    }
}

fn cf_string(text: &str) -> Cf {
    // SAFETY: the bytes are UTF-8 and copied.
    Cf(unsafe {
        CFStringCreateWithBytes(
            std::ptr::null(),
            text.as_ptr(),
            text.len() as isize,
            UTF8,
            0,
        )
    })
}

fn string_of(string: CfObject) -> String {
    if string.is_null() {
        return String::new();
    }
    // SAFETY: a live CFString; the buffer is as large as the encoding asks for.
    unsafe {
        let size = CFStringGetMaximumSizeForEncoding(CFStringGetLength(string), UTF8) + 1;
        let mut buffer = vec![0u8; usize::try_from(size).unwrap_or(1)];
        if CFStringGetCString(string, buffer.as_mut_ptr().cast(), size, UTF8) == 0 {
            return String::new();
        }
        let end = buffer
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(buffer.len());
        String::from_utf8_lossy(&buffer[..end]).into_owned()
    }
}

/// The description of a `CFError`.
fn described_cf(error: CfObject) -> String {
    if error.is_null() {
        return String::new();
    }
    // SAFETY: a live CFError; the description is copied and released.
    let description = Cf(unsafe { CFErrorCopyDescription(error) });
    string_of(description.0)
}

/// What a Network.framework error is.
#[derive(Clone, Debug)]
struct Failure {
    domain: i32,
    code: i32,
    words: String,
}

impl Failure {
    fn of(error: Object) -> Option<Self> {
        if error.is_null() {
            return None;
        }
        // SAFETY: a live `nw_error_t`, read; the CFError copy is released.
        unsafe {
            let cf = Cf(nw_error_copy_cf_error(error));
            Some(Self {
                domain: nw_error_get_error_domain(error),
                code: nw_error_get_error_code(error),
                words: described_cf(cf.0),
            })
        }
    }

    fn reason(&self) -> String {
        if self.words.is_empty() {
            format!("error {} in domain {}", self.code, self.domain)
        } else {
            self.words.clone()
        }
    }

    /// Whether this is the peer going away.
    fn is_closed(&self) -> bool {
        match self.domain {
            DOMAIN_POSIX => matches!(
                self.code,
                EPIPE | ECONNABORTED | ECONNRESET | ENOTCONN | ENODATA
            ),
            DOMAIN_TLS => matches!(
                self.code,
                SSL_CLOSED_GRACEFUL | SSL_CLOSED_ABORT | SSL_CLOSED_NO_NOTIFY
            ),
            _ => false,
        }
    }

    /// The error after the connection was made.
    fn in_phase(&self, phase: TlsPhase) -> TlsError {
        if self.is_closed() {
            TlsError::Closed(phase)
        } else if self.domain == DOMAIN_TLS {
            TlsError::Handshake {
                reason: self.reason(),
            }
        } else {
            TlsError::Transport {
                phase,
                reason: self.reason(),
            }
        }
    }
}

// ── what the callbacks and the caller share ────────────────────────────────

/// Where the connection is, as its state handler and its framer have told it.
#[derive(Default)]
struct State {
    /// TCP is connected: the framer has started.
    connected: bool,
    /// The connection is ready: TLS is up.
    ready: bool,
    /// The connection failed, was refused, or is waiting for a network that may
    /// never come — with Network.framework's error.
    failed: Option<Failure>,
    /// The connection was cancelled (by this file).
    cancelled: bool,
    /// The certificate check's refusal, in the system's words.
    refused: Option<String>,
    /// The framer, while the plaintext dialogue may still use it.
    framer: Option<Held>,
    /// What the framer parsed and the dialogue has not read.
    plaintext: VecDeque<u8>,
    /// The peer ended the socket during the dialogue.
    plaintext_ended: bool,
    /// The server sent more plaintext than [`PLAINTEXT_CEILING`] before the dialogue
    /// read it: what came is no longer kept, and the dialogue is done.
    plaintext_overflowed: bool,
    /// The framer found plaintext waiting when it was asked to pass through.
    spoke_out_of_turn: bool,
    /// A write the framer made below.
    written: bool,
    /// The answer to the outstanding receive or send.
    received: Option<Received>,
    sent: Option<Option<Failure>>,
}

impl State {
    /// **Take what the framer parsed in the dialogue**: kept while the dialogue's
    /// unread plaintext stays within [`PLAINTEXT_CEILING`]; the input that would pass
    /// it is refused instead of kept, and so is everything after it (the dialogue
    /// learns it as [`TlsError::PlaintextTooLong`], for good). `ended` is the peer's
    /// end of the socket.
    fn ingest(&mut self, bytes: &[u8], ended: bool) {
        if self.plaintext_overflowed {
            return;
        }
        if self.plaintext.len() + bytes.len() > PLAINTEXT_CEILING {
            self.plaintext_overflowed = true;
            self.plaintext.clear();
            return;
        }
        self.plaintext.extend(bytes);
        if ended {
            self.plaintext_ended = true;
        }
    }
}

/// What one receive answered.
struct Received {
    bytes: Vec<u8>,
    ended: bool,
    failure: Option<Failure>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, change: impl FnOnce(&mut State)) {
        change(&mut self.state());
        self.changed.notify_all();
    }

    /// **Wait until `done` says so**, at most `wait`; answers whether it did. The
    /// arm's one wait, on the worker `_worker` lends (`window_waits.tsv`, `# effects`,
    /// a `worker-door-body`).
    fn wait_for(
        &self,
        _worker: &WorkerCtx,
        wait: Duration,
        done: impl Fn(&State) -> bool,
    ) -> (MutexGuard<'_, State>, bool) {
        let state = self.state();
        let (state, _) = self
            .changed
            .wait_timeout_while(state, wait, |state| !done(state))
            .unwrap_or_else(PoisonError::into_inner);
        let met = done(&state);
        (state, met)
    }
}

/// How a connection starts.
pub(crate) enum Start {
    /// The handshake at once.
    Handshake,
    /// A plaintext dialogue first.
    Plaintext,
}

/// **The verify block's verdict**: the system's evaluation of the server's chain for
/// `host`, under `trust`.
fn evaluate(trust_object: Object, host: &str, trust: &TlsTrust) -> Result<(), String> {
    // SAFETY: Network.framework hands a live `sec_trust_t`; the copy is released.
    let chain = Cf(unsafe { sec_trust_copy_ref(trust_object) });
    if chain.0.is_null() {
        return Err("the server sent no certificate".to_owned());
    }
    let name = cf_string(host);
    // SAFETY: a policy for a server's certificate and this name, released on drop.
    let policy = Cf(unsafe { SecPolicyCreateSSL(1, name.0) });
    // SAFETY: the trust and the policy are live.
    let status = unsafe { SecTrustSetPolicies(chain.0, policy.0) };
    if status != 0 {
        return Err(format!(
            "the TLS policy could not be set (OSStatus {status})"
        ));
    }
    match trust {
        TlsTrust::System => {}
        #[cfg(any(test, feature = "trust-harness"))]
        TlsTrust::TestRoot(root) => {
            // SAFETY: the bytes are copied into the data, the certificate is made
            // from it, the array retains the certificate; each is released on drop.
            unsafe {
                let data = Cf(CFDataCreate(
                    std::ptr::null(),
                    root.as_ptr(),
                    root.len() as isize,
                ));
                let certificate = Cf(SecCertificateCreateWithData(std::ptr::null(), data.0));
                if certificate.0.is_null() {
                    return Err("the test root is not a certificate".to_owned());
                }
                let anchors = Cf(CFArrayCreate(
                    std::ptr::null(),
                    &certificate.0,
                    1,
                    (&raw const kCFTypeArrayCallBacks).cast(),
                ));
                if SecTrustSetAnchorCertificates(chain.0, anchors.0) != 0
                    || SecTrustSetAnchorCertificatesOnly(chain.0, 1) != 0
                {
                    return Err("the test root could not be made the only anchor".to_owned());
                }
            }
        }
    }
    let mut error: CfObject = std::ptr::null();
    // SAFETY: the trust is live and off the main thread (the verify queue); the
    // error, when written, is ours to release.
    let trusted = unsafe { SecTrustEvaluateWithError(chain.0, &mut error) };
    let error = Cf(error);
    if trusted {
        Ok(())
    } else {
        let words = described_cf(error.0);
        Err(if words.is_empty() {
            "the system did not trust the certificate".to_owned()
        } else {
            words
        })
    }
}

/// **The framer's start**: TCP is connected. Implicit TLS passes through at once; an
/// upgrade keeps the framer, parses what arrives into the dialogue's buffer and
/// writes what the dialogue sends, until [`Plain::secure`] lets TLS start.
fn framer_started(shared: &Arc<Shared>, framer: Object, upgrade: bool) -> i32 {
    if !upgrade {
        // SAFETY: called on the framer's own queue, inside its start handler.
        unsafe {
            nw_framer_pass_through_input(framer);
            nw_framer_pass_through_output(framer);
        }
        shared.update(|state| state.connected = true);
        return FRAMER_READY;
    }
    let input_shared = Arc::clone(shared);
    let input = RcBlock::new(move |framer: Object| -> usize {
        let parse_shared = Arc::clone(&input_shared);
        let parse = RcBlock::new(
            move |bytes: *mut u8, length: usize, complete: Bool| -> usize {
                let slice = if length > 0 && !bytes.is_null() {
                    // SAFETY: Network.framework hands `length` readable bytes, alive
                    // for this call.
                    unsafe { std::slice::from_raw_parts(bytes, length) }
                } else {
                    &[]
                };
                parse_shared.update(|state| {
                    state.ingest(slice, complete.as_bool() && length == 0);
                });
                length
            },
        );
        // SAFETY: on the framer's queue, inside its input handler; the parse block
        // is called synchronously.
        while unsafe {
            nw_framer_parse_input(
                framer,
                1,
                PLAINTEXT_CEILING,
                null_mut(),
                RcBlock::as_ptr(&parse),
            )
        } {
            let state = input_shared.state();
            if state.plaintext_overflowed || state.plaintext_ended {
                break;
            }
        }
        0
    });
    let output = RcBlock::new(
        move |framer: Object, _message: Object, length: usize, _complete: Bool| {
            // Nothing above writes before the framer is ready, and it passes through
            // from then on; a write that comes anyway is passed down unchanged.
            // SAFETY: on the framer's queue, inside its output handler.
            unsafe {
                let _ = nw_framer_write_output_no_copy(framer, length);
            }
        },
    );
    // SAFETY: on the framer's queue, inside its start handler; the framer keeps
    // the blocks, and this file keeps one reference to the framer.
    unsafe {
        nw_framer_set_input_handler(framer, RcBlock::as_ptr(&input));
        nw_framer_set_output_handler(framer, RcBlock::as_ptr(&output));
        let held = Held(nw_retain(framer));
        shared.update(|state| {
            state.framer = Some(held);
            state.connected = true;
        });
    }
    FRAMER_WILL_MARK_READY
}

/// **A connection before its handshake.**
pub(crate) struct Plain {
    connection: Held,
    shared: Arc<Shared>,
    timeouts: TlsTimeouts,
    host: String,
    port: u16,
    _queues: [Queue; 2],
}

impl Plain {
    pub(crate) fn open(
        worker: &WorkerCtx,
        peer: TlsPeer<'_>,
        trust: &TlsTrust,
        timeouts: TlsTimeouts,
        start: Start,
    ) -> Result<Self, TlsError> {
        let upgrade = matches!(start, Start::Plaintext);
        let host = CString::new(peer.host).map_err(|_| TlsError::Unresolved {
            host: peer.host.to_owned(),
            reason: "the name holds a NUL".to_owned(),
        })?;
        let port = CString::new(peer.port.to_string()).expect("digits have no NUL");
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            changed: Condvar::new(),
        });
        let queue = Queue::new("folio.tls.connection");
        let verify_queue = Queue::new("folio.tls.verify");

        let connect_seconds = u32::try_from(timeouts.connect.as_secs_f64().ceil() as u64)
            .unwrap_or(u32::MAX)
            .max(1);
        let configure_tcp = RcBlock::new(move |options: Object| {
            // SAFETY: Network.framework hands the TCP options it is configuring.
            unsafe { nw_tcp_options_set_connection_timeout(options, connect_seconds) }
        });
        // SAFETY: the TLS slot is disabled (TLS is added above the framer below),
        // the TCP block is copied by the call; every object made is released by
        // `Held` once the connection has its own reference.
        let parameters = Held(unsafe {
            nw_parameters_create_secure_tcp(
                _nw_parameters_configure_protocol_disable,
                RcBlock::as_ptr(&configure_tcp),
            )
        });
        // SAFETY: live parameters.
        unsafe { nw_parameters_set_prefer_no_proxy(parameters.0, true) };
        // SAFETY: the stack is the parameters' own, copied with one reference.
        let stack = Held(unsafe { nw_parameters_copy_default_protocol_stack(parameters.0) });

        let framer_shared = Arc::clone(&shared);
        let start_block = RcBlock::new(move |framer: Object| -> i32 {
            framer_started(&framer_shared, framer, upgrade)
        });
        let identifier = c"folio-tls-plaintext";
        // SAFETY: the identifier is a static C string; the definition copies the
        // block and is released once the options hold it.
        let definition = Held(unsafe {
            nw_framer_create_definition(identifier.as_ptr(), 0, RcBlock::as_ptr(&start_block))
        });
        // SAFETY: live definition.
        let framer_options = Held(unsafe { nw_framer_create_options(definition.0) });
        // SAFETY: live stack and options; TLS goes above the framer.
        unsafe { nw_protocol_stack_prepend_application_protocol(stack.0, framer_options.0) };

        // SAFETY: new TLS options, and their `sec_protocol` options copied out of
        // them and released after they are set.
        let tls = Held(unsafe { nw_tls_create_options() });
        let security = unsafe { nw_tls_copy_sec_protocol_options(tls.0) };
        let verify_shared = Arc::clone(&shared);
        let verify_host = peer.host.to_owned();
        let verify_trust = trust.clone();
        let verify = RcBlock::new(
            move |_metadata: Object, trust_object: Object, complete: *mut Block<dyn Fn(Bool)>| {
                let verdict = evaluate(trust_object, &verify_host, &verify_trust);
                let accepted = verdict.is_ok();
                if let Err(reason) = verdict {
                    verify_shared.update(|state| state.refused = Some(reason));
                }
                // SAFETY: Network.framework hands a live completion block and waits
                // for it to be called once.
                if let Some(complete) = NonNull::new(complete) {
                    unsafe { complete.as_ref() }.call((Bool::new(accepted),));
                }
            },
        );
        // SAFETY: live options; the name is copied; the block and the queue are
        // retained by the options.
        unsafe {
            sec_protocol_options_set_min_tls_protocol_version(security, TLS_1_2);
            sec_protocol_options_set_tls_server_name(security, host.as_ptr());
            sec_protocol_options_set_verify_block(
                security,
                RcBlock::as_ptr(&verify),
                verify_queue.0,
            );
            sec_release(security);
            nw_protocol_stack_prepend_application_protocol(stack.0, tls.0);
        }

        // SAFETY: the host and port are C strings, copied.
        let endpoint = Held(unsafe { nw_endpoint_create_host(host.as_ptr(), port.as_ptr()) });
        // SAFETY: live endpoint and parameters, retained by the connection.
        let connection = Held(unsafe { nw_connection_create(endpoint.0, parameters.0) });
        let state_shared = Arc::clone(&shared);
        let changed = RcBlock::new(move |state: i32, error: Object| {
            let failure = Failure::of(error);
            state_shared.update(|shared| match state {
                STATE_READY => shared.ready = true,
                STATE_WAITING | STATE_FAILED => {
                    shared.failed = Some(failure.clone().unwrap_or(Failure {
                        domain: 0,
                        code: 0,
                        words: "the connection failed".to_owned(),
                    }));
                }
                STATE_CANCELLED => shared.cancelled = true,
                _ => {}
            });
        });
        // SAFETY: live connection; the queue and the block are retained by it.
        unsafe {
            nw_connection_set_queue(connection.0, queue.0);
            nw_connection_set_state_changed_handler(connection.0, RcBlock::as_ptr(&changed));
            nw_connection_start(connection.0);
        }

        let plain = Self {
            connection,
            shared,
            timeouts,
            host: peer.host.to_owned(),
            port: peer.port,
            _queues: [queue, verify_queue],
        };
        if upgrade {
            plain.wait_connected(worker)?;
        }
        Ok(plain)
    }

    /// Wait for TCP: the framer's start, or the connection's failure.
    fn wait_connected(&self, worker: &WorkerCtx) -> Result<(), TlsError> {
        let (state, _) = self
            .shared
            .wait_for(worker, self.timeouts.connect, |state| {
                state.connected || state.failed.is_some()
            });
        if state.connected {
            return Ok(());
        }
        Err(state
            .failed
            .as_ref()
            .map_or(TlsError::TimedOut(TlsPhase::Connect), |failure| {
                self.unconnected(failure)
            }))
    }

    /// A failure before TCP connected.
    fn unconnected(&self, failure: &Failure) -> TlsError {
        match failure.domain {
            DOMAIN_DNS => TlsError::Unresolved {
                host: self.host.clone(),
                reason: failure.reason(),
            },
            DOMAIN_POSIX if failure.code == ETIMEDOUT => TlsError::TimedOut(TlsPhase::Connect),
            _ => TlsError::Unreachable {
                host: self.host.clone(),
                port: self.port,
                reason: failure.reason(),
            },
        }
    }

    pub(crate) fn read_in_the_clear(
        &mut self,
        worker: &WorkerCtx,
        out: &mut [u8],
    ) -> Result<usize, TlsError> {
        let (mut state, met) = self.shared.wait_for(worker, self.timeouts.io, |state| {
            !state.plaintext.is_empty()
                || state.plaintext_ended
                || state.plaintext_overflowed
                || state.failed.is_some()
        });
        if state.plaintext_overflowed {
            return Err(TlsError::PlaintextTooLong);
        }
        if !met {
            return Err(TlsError::TimedOut(TlsPhase::Plaintext));
        }
        if state.plaintext.is_empty() {
            if let Some(failure) = &state.failed {
                return Err(failure.in_phase(TlsPhase::Plaintext));
            }
            return Ok(0);
        }
        let count = state.plaintext.len().min(out.len());
        for (slot, byte) in out.iter_mut().zip(state.plaintext.drain(..count)) {
            *slot = byte;
        }
        Ok(count)
    }

    pub(crate) fn write_all(&mut self, worker: &WorkerCtx, data: &[u8]) -> Result<(), TlsError> {
        let framer = self.framer()?;
        let bytes = data.to_vec();
        let shared = Arc::clone(&self.shared);
        self.shared.update(|state| state.written = false);
        let write = RcBlock::new(move || {
            // SAFETY: on the framer's queue (`nw_framer_async`); the bytes are
            // copied by the call.
            unsafe { nw_framer_write_output(framer, bytes.as_ptr(), bytes.len()) };
            shared.update(|state| state.written = true);
        });
        // SAFETY: the framer is held by the shared state; the block is copied.
        unsafe { nw_framer_async(framer, RcBlock::as_ptr(&write)) };
        let (state, met) = self.shared.wait_for(worker, self.timeouts.io, |state| {
            state.written || state.failed.is_some()
        });
        if met && state.written {
            Ok(())
        } else if let Some(failure) = &state.failed {
            Err(failure.in_phase(TlsPhase::Plaintext))
        } else {
            Err(TlsError::TimedOut(TlsPhase::Plaintext))
        }
    }

    /// The framer, while the dialogue holds it.
    fn framer(&self) -> Result<Object, TlsError> {
        self.shared
            .state()
            .framer
            .as_ref()
            .map(|held| held.0)
            .ok_or(TlsError::Closed(TlsPhase::Plaintext))
    }

    #[cfg(test)]
    pub(crate) fn input_has_arrived(&mut self, worker: &WorkerCtx) -> bool {
        let (state, _) = self.shared.wait_for(worker, self.timeouts.io, |state| {
            !state.plaintext.is_empty()
                || state.plaintext_ended
                || state.plaintext_overflowed
                || state.failed.is_some()
        });
        !state.plaintext.is_empty()
    }

    /// **Let TLS start** (an upgrade's framer passes through, unless the server spoke
    /// out of turn), then wait for the handshake and the certificate check.
    pub(crate) fn secure(self, worker: &WorkerCtx) -> Result<Session, TlsError> {
        let deadline = TlsDeadline::ending_after(self.timeouts.handshake, TlsPhase::Handshake);
        let upgrading = self.shared.state().framer.is_some();
        if upgrading {
            let framer = self.framer()?;
            let shared = Arc::clone(&self.shared);
            let release = RcBlock::new(move || {
                let mut state = shared.state();
                // SAFETY: on the framer's queue (`nw_framer_async`), the only place
                // input is parsed, so nothing arrives between the look and the act.
                unsafe {
                    if state.plaintext.is_empty() && !state.plaintext_overflowed {
                        nw_framer_pass_through_input(framer);
                        nw_framer_pass_through_output(framer);
                        nw_framer_mark_ready(framer);
                    } else {
                        state.spoke_out_of_turn = true;
                        nw_framer_mark_failed_with_error(framer, EPROTO);
                    }
                }
                drop(state);
                shared.changed.notify_all();
            });
            // SAFETY: the framer is held by the shared state; the block is copied.
            unsafe { nw_framer_async(framer, RcBlock::as_ptr(&release)) };
        }
        let (mut state, _) = self
            .shared
            .wait_for(worker, deadline.remaining()?, |state| {
                state.ready || state.failed.is_some() || state.spoke_out_of_turn
            });
        // The framer is no longer the dialogue's.
        drop(state.framer.take());
        if state.plaintext_overflowed {
            return Err(TlsError::PlaintextTooLong);
        }
        if state.spoke_out_of_turn {
            return Err(TlsError::PlaintextBeforeHandshake);
        }
        if let Some(reason) = state.refused.take() {
            return Err(TlsError::CertificateRefused { reason });
        }
        if state.ready {
            drop(state);
            return Ok(Session {
                plain: self,
                ended: false,
                pending: None,
            });
        }
        let error = match &state.failed {
            Some(failure) if !state.connected => self.unconnected(failure),
            Some(failure) => failure.in_phase(TlsPhase::Handshake),
            None if state.connected => TlsError::TimedOut(TlsPhase::Handshake),
            None => TlsError::TimedOut(TlsPhase::Connect),
        };
        Err(error)
    }
}

impl Drop for Plain {
    fn drop(&mut self) {
        // The framer's handlers hold the shared state, which holds the framer: let
        // go of it so that the two can go.
        drop(self.shared.state().framer.take());
        // SAFETY: a live connection, cancelled once; its handlers may still run on
        // its queue and hold their own references to the shared state.
        unsafe { nw_connection_cancel(self.connection.0) }
    }
}

/// Copy a `dispatch_data_t`'s bytes.
fn bytes_of(data: Object) -> Vec<u8> {
    let out = Arc::new(Mutex::new(Vec::new()));
    if data.is_null() {
        return Vec::new();
    }
    let sink = Arc::clone(&out);
    let applier = RcBlock::new(
        move |_region: Object, _offset: usize, buffer: *const c_void, size: usize| -> Bool {
            if !buffer.is_null() {
                // SAFETY: dispatch hands `size` readable bytes for the call.
                let bytes = unsafe { std::slice::from_raw_parts(buffer.cast::<u8>(), size) };
                sink.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend_from_slice(bytes);
            }
            Bool::YES
        },
    );
    // SAFETY: a live data object; the applier runs synchronously.
    unsafe { dispatch_data_apply(data, RcBlock::as_ptr(&applier)) };
    drop(applier);
    Arc::try_unwrap(out)
        .map(|bytes| bytes.into_inner().unwrap_or_else(PoisonError::into_inner))
        .unwrap_or_default()
}

/// **A connection after its handshake and its certificate check.**
pub(crate) struct Session {
    plain: Plain,
    /// The stream ended with the last bytes handed out.
    ended: bool,
    /// An error that came with the last bytes handed out: the next read's answer.
    pending: Option<TlsError>,
}

/// **What one receive's answer gives a read**: the bytes it carried now, and an error
/// that came with them kept for the next read — Network.framework may hand content
/// and an error in one callback, and neither may be lost. An error is never a clean
/// end, even when the same answer says the stream is complete. Answers the read's
/// result, the error kept, and whether the stream ended cleanly.
fn answer_of_receive(
    received: Received,
    out: &mut [u8],
) -> (Result<usize, TlsError>, Option<TlsError>, bool) {
    let error = received
        .failure
        .map(|failure| failure.in_phase(TlsPhase::Read));
    if received.bytes.is_empty() {
        return match error {
            Some(error) => (Err(error), None, false),
            None => (Ok(0), None, received.ended),
        };
    }
    let count = received.bytes.len().min(out.len());
    out[..count].copy_from_slice(&received.bytes[..count]);
    let ended = received.ended && error.is_none();
    (Ok(count), error, ended)
}

impl Session {
    fn cancel_on_timeout(&self, phase: TlsPhase) -> TlsError {
        // SAFETY: a live connection; a timed-out stream is done.
        unsafe { nw_connection_cancel(self.plain.connection.0) };
        TlsError::TimedOut(phase)
    }

    pub(crate) fn read_decrypted(
        &mut self,
        worker: &WorkerCtx,
        out: &mut [u8],
    ) -> Result<usize, TlsError> {
        if let Some(error) = self.pending.take() {
            return Err(error);
        }
        if self.ended {
            return Ok(0);
        }
        let shared = Arc::clone(&self.plain.shared);
        shared.update(|state| state.received = None);
        let answer = Arc::clone(&shared);
        let completion = RcBlock::new(
            move |content: Object, context: Object, complete: Bool, error: Object| {
                let bytes = bytes_of(content);
                // SAFETY: a live content context, or none.
                let ended = complete.as_bool()
                    && (context.is_null() || unsafe { nw_content_context_get_is_final(context) });
                let failure = Failure::of(error);
                answer.update(|state| {
                    state.received = Some(Received {
                        bytes,
                        ended,
                        failure,
                    });
                });
            },
        );
        let maximum = u32::try_from(out.len()).unwrap_or(u32::MAX);
        // SAFETY: a live connection; the block is copied.
        unsafe {
            nw_connection_receive(
                self.plain.connection.0,
                1,
                maximum,
                RcBlock::as_ptr(&completion),
            );
        }
        let (mut state, met) = shared.wait_for(worker, self.plain.timeouts.io, |state| {
            state.received.is_some()
        });
        if !met {
            drop(state);
            return Err(self.cancel_on_timeout(TlsPhase::Read));
        }
        let received = state.received.take().expect("the receive answered");
        drop(state);
        let (answer, pending, ended) = answer_of_receive(received, out);
        self.pending = pending;
        self.ended = ended;
        answer
    }

    fn send(
        &mut self,
        worker: &WorkerCtx,
        data: Option<&[u8]>,
        phase: TlsPhase,
    ) -> Result<(), TlsError> {
        let shared = Arc::clone(&self.plain.shared);
        shared.update(|state| state.sent = None);
        let content = data.map_or(null_mut(), |bytes| {
            // SAFETY: the default destructor (none) copies the bytes.
            unsafe {
                dispatch_data_create(bytes.as_ptr().cast(), bytes.len(), null_mut(), null_mut())
            }
        });
        let answer = Arc::clone(&shared);
        let completion = RcBlock::new(move |error: Object| {
            let failure = Failure::of(error);
            answer.update(|state| state.sent = Some(failure));
        });
        // SAFETY: a live connection; the content is retained by the send and
        // released here; the contexts are Network.framework's own constants.
        unsafe {
            let context = if data.is_some() {
                _nw_content_context_default_message
            } else {
                _nw_content_context_final_send
            };
            nw_connection_send(
                self.plain.connection.0,
                content,
                context,
                true,
                RcBlock::as_ptr(&completion),
            );
            if !content.is_null() {
                dispatch_release(content);
            }
        }
        let (mut state, met) =
            shared.wait_for(worker, self.plain.timeouts.io, |state| state.sent.is_some());
        if !met {
            drop(state);
            return Err(self.cancel_on_timeout(phase));
        }
        match state.sent.take().expect("the send answered") {
            None => Ok(()),
            Some(failure) => Err(failure.in_phase(phase)),
        }
    }

    pub(crate) fn write_all(&mut self, worker: &WorkerCtx, data: &[u8]) -> Result<(), TlsError> {
        if data.is_empty() {
            return Ok(());
        }
        self.send(worker, Some(data), TlsPhase::Write)
    }

    /// **End the stream in order**: the final send (the write side's end), then the
    /// connection cancelled — Network.framework's graceful close, which takes the TLS
    /// layer down with its `close_notify` — waited for until the connection says it is
    /// cancelled, all inside one deadline.
    pub(crate) fn close(mut self, worker: &WorkerCtx) -> Result<(), TlsError> {
        let deadline = TlsDeadline::ending_after(self.plain.timeouts.io, TlsPhase::Write);
        self.send(worker, None, TlsPhase::Write)?;
        // SAFETY: a live connection; the stream is done with it.
        unsafe { nw_connection_cancel(self.plain.connection.0) };
        let (state, met) = self
            .plain
            .shared
            .wait_for(worker, deadline.remaining()?, |state| state.cancelled);
        drop(state);
        if met {
            Ok(())
        } else {
            Err(TlsError::TimedOut(TlsPhase::Write))
        }
    }
}

#[cfg(test)]
#[path = "macos_tls_tests.rs"]
mod tests;
