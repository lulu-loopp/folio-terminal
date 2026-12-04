//! **The TLS socket on Windows: Schannel over a `TcpStream`** — the arm of
//! [`crate::tls`] a Windows build compiles.
//!
//! Schannel is a buffer API: it never touches the socket. This file owns the socket
//! (`std::net::TcpStream`, connected straight to the host's address, so no proxy is
//! in its path), hands Schannel what arrives, and sends what Schannel produces. That
//! is also what makes an upgrade simple here: the plaintext dialogue is the same
//! socket before the first `InitializeSecurityContextW`.
//!
//! # The certificate check
//!
//! The credentials ask for **manual validation** (`SCH_CRED_MANUAL_CRED_VALIDATION`),
//! and the check is made right after the handshake and before this file hands the
//! caller a stream — so before a byte of the caller's is encrypted. It is the
//! system's check, made explicitly so that its reason can be named and so that a
//! test can give the chain engine its own root:
//!
//! - `CertGetCertificateChain` on the current user's engine (the system's roots,
//!   enterprise roots and policy included), for the server-authentication usage, with
//!   revocation checked over the chain but the root and the retrieval bounded by what
//!   is left of the handshake's deadline;
//! - `CertVerifyCertificateChainPolicy` under `CERT_CHAIN_POLICY_SSL` with the host's
//!   name (`AUTHTYPE_SERVER`), which is the host-name match Schannel's automatic
//!   validation makes. A revocation status the system could not learn (offline, no
//!   list published) is not a refusal — the soft-fail every Windows browser uses — and
//!   a certificate the system knows to be revoked is.
//!
//! A refusal is the policy's error code and the system's message for it.
//! [`TlsTrust::TestRoot`] is the one other engine, and it exists only in tests: an
//! engine whose exclusive root is the test root, which reaches nothing over the
//! network.
//!
//! # After the handshake
//!
//! TLS 1.2 and 1.3 only (`TLS_PARAMETERS` disables the rest). A TLS 1.3 server's
//! post-handshake messages (a session ticket, a key update) arrive as
//! `SEC_I_RENEGOTIATE` and are handed back to `InitializeSecurityContextW`, which is
//! what Schannel asks; a TLS 1.2 server's request to renegotiate is refused
//! ([`TlsError::RenegotiationRefused`]). `SEC_I_CONTEXT_EXPIRED` is the peer's
//! `close_notify`, and a socket that ends without one is [`TlsError::Closed`].

use std::ffi::c_void;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::ptr::null_mut;
use std::time::Duration;

use windows::Win32::Foundation::{
    SEC_E_INCOMPLETE_MESSAGE, SEC_E_OK, SEC_I_CONTEXT_EXPIRED, SEC_I_CONTINUE_NEEDED,
    SEC_I_INCOMPLETE_CREDENTIALS, SEC_I_RENEGOTIATE,
};
use windows::Win32::Security::Authentication::Identity::{
    AcquireCredentialsHandleW, ApplyControlToken, DecryptMessage, DeleteSecurityContext,
    EncryptMessage, FreeContextBuffer, FreeCredentialsHandle, ISC_REQ_ALLOCATE_MEMORY,
    ISC_REQ_CONFIDENTIALITY, ISC_REQ_EXTENDED_ERROR, ISC_REQ_FLAGS, ISC_REQ_REPLAY_DETECT,
    ISC_REQ_SEQUENCE_DETECT, ISC_REQ_STREAM, ISC_REQ_USE_SUPPLIED_CREDS,
    InitializeSecurityContextW, QueryContextAttributesW, SCH_CRED_MANUAL_CRED_VALIDATION,
    SCH_CRED_NO_DEFAULT_CREDS, SCH_CREDENTIALS, SCH_CREDENTIALS_VERSION, SCH_USE_STRONG_CRYPTO,
    SCHANNEL_SHUTDOWN, SECBUFFER_ALERT, SECBUFFER_DATA, SECBUFFER_EMPTY, SECBUFFER_EXTRA,
    SECBUFFER_STREAM_HEADER, SECBUFFER_STREAM_TRAILER, SECBUFFER_TOKEN, SECBUFFER_VERSION,
    SECPKG_ATTR_CONNECTION_INFO, SECPKG_ATTR_REMOTE_CERT_CONTEXT, SECPKG_ATTR_STREAM_SIZES,
    SECPKG_CRED, SECPKG_CRED_OUTBOUND, SP_PROT_SSL2_CLIENT, SP_PROT_SSL2_SERVER,
    SP_PROT_SSL3_CLIENT, SP_PROT_SSL3_SERVER, SP_PROT_TLS1_0_CLIENT, SP_PROT_TLS1_0_SERVER,
    SP_PROT_TLS1_1_CLIENT, SP_PROT_TLS1_1_SERVER, SP_PROT_TLS1_3_CLIENT, SP_PROT_TLS1_3_SERVER,
    SecBuffer, SecBufferDesc, SecPkgContext_ConnectionInfo, SecPkgContext_StreamSizes,
    TLS_PARAMETERS, UNISP_NAME_W,
};
use windows::Win32::Security::Credentials::SecHandle;
use windows::Win32::Security::Cryptography::{
    AUTHTYPE_SERVER, CERT_CHAIN_CONTEXT, CERT_CHAIN_PARA,
    CERT_CHAIN_POLICY_IGNORE_ALL_REV_UNKNOWN_FLAGS, CERT_CHAIN_POLICY_PARA, CERT_CHAIN_POLICY_SSL,
    CERT_CHAIN_POLICY_STATUS, CERT_CHAIN_REVOCATION_ACCUMULATIVE_TIMEOUT,
    CERT_CHAIN_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT, CERT_CONTEXT, CERT_USAGE_MATCH, CTL_USAGE,
    CertFreeCertificateChain, CertFreeCertificateContext, CertGetCertificateChain,
    CertVerifyCertificateChainPolicy, HCERTCHAINENGINE, HTTPSPolicyCallbackData,
    HTTPSPolicyCallbackData_0, USAGE_MATCH_TYPE_AND, szOID_PKIX_KP_SERVER_AUTH,
};
use windows::core::{HRESULT, PCWSTR, PSTR, PWSTR};

use super::{TlsDeadline, TlsError, TlsPeer, TlsPhase, TlsTimeouts, TlsTrust};
use crate::admission::WorkerCtx;

/// **The most one flight of handshake messages may be** before it is refused: a
/// server's certificate chain is the large part, and a few kilobytes is usual.
const HANDSHAKE_CEILING: usize = 64 * 1024;

/// How much one read of the socket asks for.
const READ_CHUNK: usize = 16 * 1024;

/// **What one read of the socket asks for**: [`READ_CHUNK`], or in a test what the
/// test set on its own thread — a few bytes, to make every flight and record arrive
/// in pieces.
fn read_chunk() -> usize {
    #[cfg(test)]
    {
        let asked = READ_CHUNK_FOR_TESTS.with(std::cell::Cell::get);
        if asked > 0 {
            return asked;
        }
    }
    READ_CHUNK
}

#[cfg(test)]
thread_local! {
    /// A test's read size on this thread; zero is [`READ_CHUNK`].
    pub(crate) static READ_CHUNK_FOR_TESTS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// What the client asks of every `InitializeSecurityContextW`.
const CLIENT_REQUEST: ISC_REQ_FLAGS = ISC_REQ_FLAGS(
    ISC_REQ_SEQUENCE_DETECT.0
        | ISC_REQ_REPLAY_DETECT.0
        | ISC_REQ_CONFIDENTIALITY.0
        | ISC_REQ_ALLOCATE_MEMORY.0
        | ISC_REQ_STREAM.0
        | ISC_REQ_EXTENDED_ERROR.0
        | ISC_REQ_USE_SUPPLIED_CREDS.0,
);

/// **The protocols refused**: everything older than TLS 1.2, both directions.
const DISABLED_PROTOCOLS: u32 = SP_PROT_SSL2_CLIENT
    | SP_PROT_SSL2_SERVER
    | SP_PROT_SSL3_CLIENT
    | SP_PROT_SSL3_SERVER
    | SP_PROT_TLS1_0_CLIENT
    | SP_PROT_TLS1_0_SERVER
    | SP_PROT_TLS1_1_CLIENT
    | SP_PROT_TLS1_1_SERVER;

/// How a connection starts.
pub(crate) enum Start {
    /// The handshake at once.
    Handshake,
    /// A plaintext dialogue first.
    Plaintext,
}

/// The system's words for a status, with its code.
fn described(status: HRESULT) -> String {
    let words = status.message();
    let words = words.trim().trim_end_matches('.');
    // The code as the system prints it, so a person can search for it.
    #[expect(
        clippy::cast_sign_loss,
        reason = "an HRESULT is printed as its unsigned bit pattern, the way Windows does"
    )]
    let code = status.0 as u32;
    if words.is_empty() {
        format!("{code:#010x}")
    } else {
        format!("{words} ({code:#010x})")
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A socket error, in its phase.
fn socket_failure(error: &std::io::Error, phase: TlsPhase) -> TlsError {
    match error.kind() {
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => TlsError::TimedOut(phase),
        std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::ConnectionAborted => {
            TlsError::Closed(phase)
        }
        _ => TlsError::Transport {
            phase,
            reason: error.to_string(),
        },
    }
}

/// **Read some bytes**, waiting at most `wait`; `Ok(0)` is the peer's end of the socket.
fn read_some(
    socket: &mut TcpStream,
    out: &mut [u8],
    wait: Duration,
    phase: TlsPhase,
) -> Result<usize, TlsError> {
    socket
        .set_read_timeout(Some(wait))
        .map_err(|error| socket_failure(&error, phase))?;
    loop {
        match socket.read(out) {
            Ok(count) => return Ok(count),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(socket_failure(&error, phase)),
        }
    }
}

/// **Send all of `data` before `deadline`**: each write waits only for what is left
/// of it, so a peer that takes a little at a time cannot stretch the call.
fn send_all(socket: &mut TcpStream, data: &[u8], deadline: TlsDeadline) -> Result<(), TlsError> {
    let phase = deadline.phase;
    let mut rest = data;
    while !rest.is_empty() {
        socket
            .set_write_timeout(Some(deadline.remaining()?))
            .map_err(|error| socket_failure(&error, phase))?;
        match socket.write(rest) {
            Ok(0) => return Err(TlsError::Closed(phase)),
            Ok(count) => rest = &rest[count..],
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => return Err(socket_failure(&error, phase)),
        }
    }
    Ok(())
}

// ── owned handles ───────────────────────────────────────────────────────────

/// A credentials handle Schannel gave this file; freed on drop.
pub(crate) struct Credentials(SecHandle);

impl Drop for Credentials {
    fn drop(&mut self) {
        // SAFETY: acquired by `acquire` and freed once, here.
        unsafe {
            let _ = FreeCredentialsHandle(&self.0);
        }
    }
}

/// A security context, once the first handshake call made one; deleted on drop.
#[derive(Default)]
pub(crate) struct Context(Option<SecHandle>);

impl Context {
    fn handle(&self) -> Result<&SecHandle, TlsError> {
        self.0.as_ref().ok_or_else(|| TlsError::Handshake {
            reason: "Schannel made no security context".to_owned(),
        })
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        if let Some(handle) = self.0.take() {
            // SAFETY: made by the handshake and deleted once, here.
            unsafe {
                let _ = DeleteSecurityContext(&handle);
            }
        }
    }
}

/// A buffer Schannel allocated (`ISC_REQ_ALLOCATE_MEMORY`); freed on drop.
struct Allocated(SecBuffer);

impl Allocated {
    /// The bytes, or none.
    fn bytes(&self) -> &[u8] {
        if self.0.pvBuffer.is_null() || self.0.cbBuffer == 0 {
            &[]
        } else {
            // SAFETY: Schannel allocated `cbBuffer` bytes at `pvBuffer`, which live
            // until the drop below.
            unsafe {
                std::slice::from_raw_parts(self.0.pvBuffer.cast::<u8>(), self.0.cbBuffer as usize)
            }
        }
    }
}

impl Drop for Allocated {
    fn drop(&mut self) {
        if !self.0.pvBuffer.is_null() {
            // SAFETY: allocated by Schannel for this buffer, freed once.
            unsafe {
                let _ = FreeContextBuffer(self.0.pvBuffer);
            }
        }
    }
}

/// A certificate context the system handed this file; freed on drop.
struct CertificateHeld(*mut CERT_CONTEXT);

impl Drop for CertificateHeld {
    fn drop(&mut self) {
        // SAFETY: handed by `QueryContextAttributesW`, freed once.
        unsafe {
            let _ = CertFreeCertificateContext(Some(self.0.cast_const()));
        }
    }
}

/// A chain the system built; freed on drop.
struct ChainHeld(*mut CERT_CHAIN_CONTEXT);

impl Drop for ChainHeld {
    fn drop(&mut self) {
        // SAFETY: built by `CertGetCertificateChain`, freed once.
        unsafe { CertFreeCertificateChain(self.0) }
    }
}

/// **Credentials for Schannel**: outbound for the client, with manual validation and
/// no client certificate; inbound for a test server, with its certificate.
fn acquire(
    use_: SECPKG_CRED,
    certificates: &mut [*mut CERT_CONTEXT],
) -> Result<Credentials, TlsError> {
    let mut parameters = TLS_PARAMETERS {
        grbitDisabledProtocols: DISABLED_PROTOCOLS,
        ..Default::default()
    };
    let client = use_ == SECPKG_CRED_OUTBOUND;
    let flags = if client {
        SCH_CRED_MANUAL_CRED_VALIDATION.0 | SCH_CRED_NO_DEFAULT_CREDS.0 | SCH_USE_STRONG_CRYPTO.0
    } else {
        SCH_USE_STRONG_CRYPTO.0
    };
    let credentials = SCH_CREDENTIALS {
        dwVersion: SCH_CREDENTIALS_VERSION,
        cCreds: certificates.len() as u32,
        paCred: if certificates.is_empty() {
            null_mut()
        } else {
            certificates.as_mut_ptr()
        },
        dwFlags: flags,
        cTlsParameters: 1,
        pTlsParameters: &raw mut parameters,
        ..Default::default()
    };
    let mut handle = SecHandle::default();
    // SAFETY: `credentials` and what it points at live across the call; the handle
    // is an output.
    unsafe {
        AcquireCredentialsHandleW(
            PCWSTR::null(),
            UNISP_NAME_W,
            use_,
            None,
            Some((&raw const credentials).cast()),
            None,
            None,
            &mut handle,
            None,
        )
    }
    .map_err(|error| TlsError::Handshake {
        reason: format!("Schannel gave no credentials: {}", described(error.code())),
    })?;
    Ok(Credentials(handle))
}

// ── the client before its handshake ────────────────────────────────────────

/// **A connection before its handshake**: the socket, connected straight to one of
/// the host's addresses.
pub(crate) struct Plain {
    socket: TcpStream,
    host: String,
    trust: TlsTrust,
    timeouts: TlsTimeouts,
    upgrade: bool,
}

impl Plain {
    pub(crate) fn open(
        _worker: &WorkerCtx,
        peer: TlsPeer<'_>,
        trust: &TlsTrust,
        timeouts: TlsTimeouts,
        start: Start,
    ) -> Result<Self, TlsError> {
        // One deadline for the whole of connecting: the name's resolution, then every
        // address in turn with what is left. The resolution itself is the system's
        // (`getaddrinfo`), which takes no deadline: a resolver slower than the whole
        // deadline is answered when it returns, as a timeout (the contract's limit).
        let deadline = TlsDeadline::ending_after(timeouts.connect, TlsPhase::Connect);
        let addresses: Vec<_> = (peer.host, peer.port)
            .to_socket_addrs()
            .map_err(|error| TlsError::Unresolved {
                host: peer.host.to_owned(),
                reason: error.to_string(),
            })?
            .collect();
        let mut last = None;
        for address in &addresses {
            let left = match deadline.remaining() {
                Ok(left) => left,
                Err(timed_out) => {
                    last = Some(timed_out);
                    break;
                }
            };
            match TcpStream::connect_timeout(address, left) {
                Ok(socket) => {
                    socket
                        .set_nodelay(true)
                        .map_err(|error| TlsError::Transport {
                            phase: TlsPhase::Connect,
                            reason: error.to_string(),
                        })?;
                    return Ok(Self {
                        socket,
                        host: peer.host.to_owned(),
                        trust: trust.clone(),
                        timeouts,
                        upgrade: matches!(start, Start::Plaintext),
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::TimedOut => {
                    last = Some(TlsError::TimedOut(TlsPhase::Connect));
                }
                Err(error) => {
                    last = Some(TlsError::Unreachable {
                        host: peer.host.to_owned(),
                        port: peer.port,
                        reason: error.to_string(),
                    });
                }
            }
        }
        Err(last.unwrap_or_else(|| TlsError::Unresolved {
            host: peer.host.to_owned(),
            reason: "the name has no address".to_owned(),
        }))
    }

    pub(crate) fn read_in_the_clear(
        &mut self,
        _worker: &WorkerCtx,
        out: &mut [u8],
    ) -> Result<usize, TlsError> {
        read_some(&mut self.socket, out, self.timeouts.io, TlsPhase::Plaintext)
    }

    pub(crate) fn write_all(&mut self, _worker: &WorkerCtx, data: &[u8]) -> Result<(), TlsError> {
        let deadline = TlsDeadline::ending_after(self.timeouts.io, TlsPhase::Plaintext);
        send_all(&mut self.socket, data, deadline)
    }

    /// Tests only: a peek, which returns when a byte is there (bounded by the read
    /// deadline the dialogue's last read left on the socket).
    #[cfg(test)]
    pub(crate) fn input_has_arrived(&mut self, _worker: &WorkerCtx) -> bool {
        let mut probe = [0u8; 1];
        matches!(self.socket.peek(&mut probe), Ok(count) if count > 0)
    }

    /// **Hand shake, then check the certificate**, and only then answer a session.
    pub(crate) fn secure(mut self, _worker: &WorkerCtx) -> Result<Session, TlsError> {
        if self.upgrade {
            self.refuse_early_bytes()?;
        }
        let deadline = TlsDeadline::ending_after(self.timeouts.handshake, TlsPhase::Handshake);
        let host = wide(&self.host);
        let credentials = acquire(SECPKG_CRED_OUTBOUND, &mut [])?;
        let (context, leftover) =
            client_handshake(&mut self.socket, &credentials, &host, deadline)?;
        verify(context.handle()?, &self.host, &self.trust, deadline)?;
        let records = Records::new(self.socket, context, leftover, self.timeouts.io)?;
        Ok(Session {
            records,
            credentials,
            host,
        })
    }

    /// **Bytes the server sent before this side's hello** are a server speaking out
    /// of turn after the dialogue: refused, never handed to the handshake.
    fn refuse_early_bytes(&mut self) -> Result<(), TlsError> {
        let failure = |error: std::io::Error| TlsError::Transport {
            phase: TlsPhase::Plaintext,
            reason: error.to_string(),
        };
        self.socket.set_nonblocking(true).map_err(failure)?;
        let mut probe = [0u8; 1];
        let waiting = self.socket.peek(&mut probe);
        self.socket.set_nonblocking(false).map_err(failure)?;
        match waiting {
            Ok(0) => Err(TlsError::Closed(TlsPhase::Plaintext)),
            Ok(_) => Err(TlsError::PlaintextBeforeHandshake),
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(()),
            Err(error) => Err(failure(error)),
        }
    }
}

/// **The client's handshake**: `InitializeSecurityContextW` until it says done,
/// answering what the context still holds unread (early records of the stream).
fn client_handshake(
    socket: &mut TcpStream,
    credentials: &Credentials,
    host: &[u16],
    deadline: TlsDeadline,
) -> Result<(Context, Vec<u8>), TlsError> {
    let mut context = Context::default();
    let mut inbound: Vec<u8> = Vec::new();
    let mut first = true;
    let mut need_read = false;
    loop {
        if need_read {
            receive_more(socket, &mut inbound, deadline)?;
        }
        let mut input = [
            SecBuffer {
                cbBuffer: inbound.len() as u32,
                BufferType: SECBUFFER_TOKEN,
                pvBuffer: inbound.as_mut_ptr().cast(),
            },
            SecBuffer {
                cbBuffer: 0,
                BufferType: SECBUFFER_EMPTY,
                pvBuffer: null_mut(),
            },
        ];
        let input_description = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 2,
            pBuffers: input.as_mut_ptr(),
        };
        let mut output = [
            SecBuffer {
                cbBuffer: 0,
                BufferType: SECBUFFER_TOKEN,
                pvBuffer: null_mut(),
            },
            SecBuffer {
                cbBuffer: 0,
                BufferType: SECBUFFER_ALERT,
                pvBuffer: null_mut(),
            },
        ];
        let mut output_description = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 2,
            pBuffers: output.as_mut_ptr(),
        };
        let mut handle = context.0.unwrap_or_default();
        let handle_at: *mut SecHandle = &raw mut handle;
        let mut attributes = 0u32;
        // SAFETY: every buffer and description lives across the call; the context is
        // the one this loop made (none on the first call), and its new value is
        // written to the same handle, which Schannel allows.
        let status = unsafe {
            InitializeSecurityContextW(
                Some(&raw const credentials.0),
                if first {
                    None
                } else {
                    Some(handle_at.cast_const())
                },
                Some(host.as_ptr()),
                CLIENT_REQUEST,
                0,
                0,
                if first {
                    None
                } else {
                    Some(&raw const input_description)
                },
                0,
                Some(handle_at),
                Some(&raw mut output_description),
                &mut attributes,
                None,
            )
        };
        if context.0.is_none() && status.0 >= 0 {
            context.0 = Some(handle);
        }
        first = false;
        let token = Allocated(output[0]);
        let _alert = Allocated(output[1]);
        if !token.bytes().is_empty() {
            send_all(socket, token.bytes(), deadline)?;
        }
        match status {
            SEC_E_OK => return Ok((context, extra_of(&input[1], &inbound))),
            SEC_I_CONTINUE_NEEDED => {
                inbound = extra_of(&input[1], &inbound);
                need_read = inbound.is_empty();
            }
            SEC_E_INCOMPLETE_MESSAGE => need_read = true,
            SEC_I_INCOMPLETE_CREDENTIALS => need_read = false,
            failure => {
                return Err(TlsError::Handshake {
                    reason: described(failure),
                });
            }
        }
    }
}

/// The unread tail an input's `SECBUFFER_EXTRA` names, or nothing.
fn extra_of(buffer: &SecBuffer, inbound: &[u8]) -> Vec<u8> {
    if buffer.BufferType == SECBUFFER_EXTRA && buffer.cbBuffer > 0 {
        let length = (buffer.cbBuffer as usize).min(inbound.len());
        inbound[inbound.len() - length..].to_vec()
    } else {
        Vec::new()
    }
}

/// Read more of a handshake flight into `inbound`, under the handshake's deadline and
/// ceiling.
fn receive_more(
    socket: &mut TcpStream,
    inbound: &mut Vec<u8>,
    deadline: TlsDeadline,
) -> Result<(), TlsError> {
    if inbound.len() >= HANDSHAKE_CEILING {
        return Err(TlsError::Handshake {
            reason: format!("the server's handshake was larger than {HANDSHAKE_CEILING} bytes"),
        });
    }
    let mut chunk = vec![0u8; read_chunk()];
    let count = read_some(
        socket,
        &mut chunk,
        deadline.remaining()?,
        TlsPhase::Handshake,
    )?;
    if count == 0 {
        return Err(TlsError::Closed(TlsPhase::Handshake));
    }
    inbound.extend_from_slice(&chunk[..count]);
    Ok(())
}

// ── the certificate check ───────────────────────────────────────────────────

/// The chain engine a trust names: the current user's (none of this file's own),
/// or a test's exclusive-root engine.
struct Engine {
    handle: Option<HCERTCHAINENGINE>,
}

impl Drop for Engine {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            // SAFETY: made by `for_trust`, freed once.
            unsafe {
                windows::Win32::Security::Cryptography::CertFreeCertificateChainEngine(Some(handle))
            }
        }
    }
}

impl Engine {
    fn for_trust(trust: &TlsTrust) -> Result<Self, TlsError> {
        match trust {
            TlsTrust::System => Ok(Self { handle: None }),
            #[cfg(any(test, feature = "trust-harness"))]
            TlsTrust::TestRoot(root) => {
                use windows::Win32::Security::Cryptography::{
                    CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL, CERT_CHAIN_ENGINE_CONFIG,
                    CertCreateCertificateChainEngine,
                };
                let roots = crate::trust::arm::Store::of_certificates(std::slice::from_ref(root))
                    .map_err(|refusal| TlsError::Handshake {
                    reason: format!("the test root: {refusal:?}"),
                })?;
                let config = CERT_CHAIN_ENGINE_CONFIG {
                    cbSize: size_of::<CERT_CHAIN_ENGINE_CONFIG>() as u32,
                    dwFlags: CERT_CHAIN_CACHE_ONLY_URL_RETRIEVAL,
                    hExclusiveRoot: roots.0,
                    ..Default::default()
                };
                let mut handle = HCERTCHAINENGINE::default();
                // SAFETY: the configuration is sized and its store is live; the
                // engine keeps its own reference to the store.
                unsafe { CertCreateCertificateChainEngine(&config, &mut handle) }.map_err(
                    |error| TlsError::Handshake {
                        reason: format!("the test engine: {}", described(error.code())),
                    },
                )?;
                Ok(Self {
                    handle: Some(handle),
                })
            }
        }
    }
}

/// **The system's verdict on the server's certificate for `host`.**
fn verify(
    context: &SecHandle,
    host: &str,
    trust: &TlsTrust,
    deadline: TlsDeadline,
) -> Result<(), TlsError> {
    let mut remote: *mut CERT_CONTEXT = null_mut();
    // SAFETY: the context finished its handshake; the attribute is a pointer to a
    // certificate context, written to `remote`.
    unsafe {
        QueryContextAttributesW(
            context,
            SECPKG_ATTR_REMOTE_CERT_CONTEXT,
            (&raw mut remote).cast::<c_void>(),
        )
    }
    .map_err(|error| TlsError::CertificateRefused {
        reason: format!(
            "the server sent no certificate: {}",
            described(error.code())
        ),
    })?;
    let remote = CertificateHeld(remote);
    let engine = Engine::for_trust(trust)?;
    let mut usages = [PSTR(szOID_PKIX_KP_SERVER_AUTH.0.cast_mut())];
    let retrieval = deadline.remaining()?;
    let parameters = CERT_CHAIN_PARA {
        cbSize: size_of::<CERT_CHAIN_PARA>() as u32,
        RequestedUsage: CERT_USAGE_MATCH {
            dwType: USAGE_MATCH_TYPE_AND,
            Usage: CTL_USAGE {
                cUsageIdentifier: 1,
                rgpszUsageIdentifier: usages.as_mut_ptr(),
            },
        },
        dwUrlRetrievalTimeout: u32::try_from(retrieval.as_millis()).unwrap_or(u32::MAX),
        ..Default::default()
    };
    let mut chain: *mut CERT_CHAIN_CONTEXT = null_mut();
    // SAFETY: `remote` is live, its own store is the additional store, and the
    // parameters live across the call.
    unsafe {
        CertGetCertificateChain(
            engine.handle,
            remote.0,
            None,
            Some((*remote.0).hCertStore),
            &parameters,
            CERT_CHAIN_REVOCATION_CHECK_CHAIN_EXCLUDE_ROOT
                | CERT_CHAIN_REVOCATION_ACCUMULATIVE_TIMEOUT,
            None,
            &mut chain,
        )
    }
    .map_err(|error| TlsError::CertificateRefused {
        reason: described(error.code()),
    })?;
    let chain = ChainHeld(chain);
    let mut name = wide(host);
    let mut ssl = HTTPSPolicyCallbackData {
        Anonymous: HTTPSPolicyCallbackData_0 {
            cbStruct: size_of::<HTTPSPolicyCallbackData>() as u32,
        },
        dwAuthType: AUTHTYPE_SERVER,
        fdwChecks: 0,
        pwszServerName: PWSTR(name.as_mut_ptr()),
    };
    let policy = CERT_CHAIN_POLICY_PARA {
        cbSize: size_of::<CERT_CHAIN_POLICY_PARA>() as u32,
        dwFlags: CERT_CHAIN_POLICY_IGNORE_ALL_REV_UNKNOWN_FLAGS,
        pvExtraPolicyPara: (&raw mut ssl).cast(),
    };
    let mut status = CERT_CHAIN_POLICY_STATUS {
        cbSize: size_of::<CERT_CHAIN_POLICY_STATUS>() as u32,
        ..Default::default()
    };
    // SAFETY: the chain is live; the policy's parameters and the host's name live
    // across the call.
    let ran = unsafe {
        CertVerifyCertificateChainPolicy(CERT_CHAIN_POLICY_SSL, chain.0, &policy, &mut status)
    };
    if !ran.as_bool() {
        return Err(TlsError::CertificateRefused {
            reason: "the system could not apply its TLS policy to the chain".to_owned(),
        });
    }
    if status.dwError != 0 {
        #[expect(
            clippy::cast_possible_wrap,
            reason = "the policy's error is an HRESULT carried in a DWORD"
        )]
        let code = HRESULT(status.dwError as i32);
        return Err(TlsError::CertificateRefused {
            reason: described(code),
        });
    }
    Ok(())
}

// ── the record layer ────────────────────────────────────────────────────────

/// What a decryption left.
enum Decrypted {
    /// Some plaintext (perhaps none) and perhaps more records.
    Records,
    /// The peer's `close_notify`.
    Ended,
    /// A post-handshake message for the context, in `inbound`.
    Renegotiate,
    /// Less than one record: read more.
    Incomplete,
}

/// **Records over a socket** with a finished context: what both a client's session
/// and a test server's use.
pub(crate) struct Records {
    socket: TcpStream,
    context: Context,
    sizes: SecPkgContext_StreamSizes,
    /// Received and not yet decrypted.
    inbound: Vec<u8>,
    /// Decrypted and not yet read: `plain[plain_start..]`.
    plain: Vec<u8>,
    plain_start: usize,
    /// Whether the session is TLS 1.3, whose post-handshake messages are not a
    /// renegotiation.
    tls13: bool,
    /// The peer's `close_notify` has been decrypted: nothing more comes.
    ended: bool,
    io: Duration,
    /// How many post-handshake messages a read handed to the context, for the tests
    /// that must see one handled.
    #[cfg(test)]
    post_handshake_messages: usize,
}

impl Records {
    fn new(
        socket: TcpStream,
        context: Context,
        leftover: Vec<u8>,
        io: Duration,
    ) -> Result<Self, TlsError> {
        let handle = context.handle()?;
        let mut sizes = SecPkgContext_StreamSizes::default();
        // SAFETY: the context is finished; the attribute writes `sizes`.
        unsafe {
            QueryContextAttributesW(handle, SECPKG_ATTR_STREAM_SIZES, (&raw mut sizes).cast())
        }
        .map_err(|error| TlsError::Handshake {
            reason: described(error.code()),
        })?;
        let mut connection = SecPkgContext_ConnectionInfo::default();
        // SAFETY: as above, for the connection's protocol.
        unsafe {
            QueryContextAttributesW(
                handle,
                SECPKG_ATTR_CONNECTION_INFO,
                (&raw mut connection).cast(),
            )
        }
        .map_err(|error| TlsError::Handshake {
            reason: described(error.code()),
        })?;
        Ok(Self {
            socket,
            context,
            sizes,
            inbound: leftover,
            plain: Vec::new(),
            plain_start: 0,
            tls13: connection.dwProtocol & (SP_PROT_TLS1_3_CLIENT | SP_PROT_TLS1_3_SERVER) != 0,
            ended: false,
            io,
            #[cfg(test)]
            post_handshake_messages: 0,
        })
    }

    /// The most one record may take on the wire.
    fn record_ceiling(&self) -> usize {
        (self.sizes.cbHeader + self.sizes.cbMaximumMessage + self.sizes.cbTrailer) as usize
    }

    /// **Decrypt what `inbound` holds**, moving its plaintext to `plain` and keeping
    /// the rest.
    fn decrypt(&mut self) -> Result<Decrypted, TlsError> {
        let empty = SecBuffer {
            cbBuffer: 0,
            BufferType: SECBUFFER_EMPTY,
            pvBuffer: null_mut(),
        };
        let mut buffers = [
            SecBuffer {
                cbBuffer: self.inbound.len() as u32,
                BufferType: SECBUFFER_DATA,
                pvBuffer: self.inbound.as_mut_ptr().cast(),
            },
            empty,
            empty,
            empty,
        ];
        let description = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 4,
            pBuffers: buffers.as_mut_ptr(),
        };
        // SAFETY: the buffers point into `inbound`, which Schannel decrypts in place
        // and which lives across the call.
        let status = unsafe { DecryptMessage(self.context.handle()?, &description, 0, None) };
        match status {
            SEC_E_OK | SEC_I_RENEGOTIATE | SEC_I_CONTEXT_EXPIRED => {
                if self.plain_start == self.plain.len() {
                    self.plain.clear();
                    self.plain_start = 0;
                }
                let mut extra = Vec::new();
                for buffer in &buffers {
                    if buffer.pvBuffer.is_null() || buffer.cbBuffer == 0 {
                        continue;
                    }
                    // SAFETY: Schannel points these buffers into `inbound`, still
                    // live.
                    let bytes = unsafe {
                        std::slice::from_raw_parts(
                            buffer.pvBuffer.cast::<u8>(),
                            buffer.cbBuffer as usize,
                        )
                    };
                    // Only a record of application data decrypts to plaintext. At
                    // `close_notify` the alert's record is handed back as it came,
                    // still typed as data, and a post-handshake message's record
                    // (`SEC_I_RENEGOTIATE`) holds the context's business, not the
                    // caller's: neither is plaintext.
                    if buffer.BufferType == SECBUFFER_DATA && status == SEC_E_OK {
                        self.plain.extend_from_slice(bytes);
                    } else if buffer.BufferType == SECBUFFER_EXTRA {
                        extra = bytes.to_vec();
                    }
                }
                self.inbound = extra;
                Ok(match status {
                    SEC_I_CONTEXT_EXPIRED => Decrypted::Ended,
                    SEC_I_RENEGOTIATE => Decrypted::Renegotiate,
                    _ => Decrypted::Records,
                })
            }
            SEC_E_INCOMPLETE_MESSAGE => Ok(Decrypted::Incomplete),
            failure => Err(TlsError::Transport {
                phase: TlsPhase::Read,
                reason: described(failure),
            }),
        }
    }

    /// Hand out decrypted bytes, if there are any.
    fn take_plain(&mut self, out: &mut [u8]) -> usize {
        let available = &self.plain[self.plain_start..];
        let count = available.len().min(out.len());
        out[..count].copy_from_slice(&available[..count]);
        self.plain_start += count;
        count
    }

    /// **Read at most `out.len()` bytes before `deadline`**, `Ok(0)` at the peer's
    /// `close_notify`; `post_handshake` is handed a post-handshake message, under the
    /// same deadline. The deadline is the call's, whole: records that bring nothing
    /// (empty ones, post-handshake messages) do not extend it.
    fn read(
        &mut self,
        out: &mut [u8],
        deadline: TlsDeadline,
        post_handshake: &mut dyn FnMut(&mut Self, TlsDeadline) -> Result<(), TlsError>,
    ) -> Result<usize, TlsError> {
        loop {
            let count = self.take_plain(out);
            if count > 0 || self.ended {
                return Ok(count);
            }
            if !self.inbound.is_empty() {
                match self.decrypt()? {
                    Decrypted::Records => continue,
                    Decrypted::Ended => {
                        self.ended = true;
                        return Ok(self.take_plain(out));
                    }
                    Decrypted::Renegotiate => {
                        #[cfg(test)]
                        {
                            self.post_handshake_messages += 1;
                        }
                        post_handshake(self, deadline)?;
                        continue;
                    }
                    Decrypted::Incomplete => {}
                }
            }
            self.read_more_ciphertext(deadline)?;
        }
    }

    /// **Read more ciphertext into `inbound`** before `deadline`: what a record or a
    /// post-handshake message still lacks. A socket that ends here is
    /// [`TlsError::Closed`] in the deadline's phase.
    fn read_more_ciphertext(&mut self, deadline: TlsDeadline) -> Result<(), TlsError> {
        if self.inbound.len() >= self.record_ceiling() {
            return Err(TlsError::Transport {
                phase: deadline.phase,
                reason: "the server sent a record larger than TLS allows".to_owned(),
            });
        }
        let mut chunk = vec![0u8; read_chunk()];
        let count = read_some(
            &mut self.socket,
            &mut chunk,
            deadline.remaining()?,
            deadline.phase,
        )?;
        if count == 0 {
            return Err(TlsError::Closed(deadline.phase));
        }
        self.inbound.extend_from_slice(&chunk[..count]);
        Ok(())
    }

    /// **Encrypt and send all of `data`** before `deadline`, one record at a time.
    fn write_all(&mut self, data: &[u8], deadline: TlsDeadline) -> Result<(), TlsError> {
        for piece in data.chunks(self.sizes.cbMaximumMessage as usize) {
            let record = self.sealed_record(piece)?;
            send_all(&mut self.socket, &record, deadline)?;
        }
        Ok(())
    }

    /// **One record of application data**, encrypted: `piece` is at most the
    /// context's largest message (and may be empty).
    fn sealed_record(&mut self, piece: &[u8]) -> Result<Vec<u8>, TlsError> {
        let header = self.sizes.cbHeader as usize;
        let trailer = self.sizes.cbTrailer as usize;
        {
            let mut record = vec![0u8; header + piece.len() + trailer];
            record[header..header + piece.len()].copy_from_slice(piece);
            let (head, rest) = record.split_at_mut(header);
            let (body, tail) = rest.split_at_mut(piece.len());
            let mut buffers = [
                SecBuffer {
                    cbBuffer: header as u32,
                    BufferType: SECBUFFER_STREAM_HEADER,
                    pvBuffer: head.as_mut_ptr().cast(),
                },
                SecBuffer {
                    cbBuffer: piece.len() as u32,
                    BufferType: SECBUFFER_DATA,
                    pvBuffer: body.as_mut_ptr().cast(),
                },
                SecBuffer {
                    cbBuffer: trailer as u32,
                    BufferType: SECBUFFER_STREAM_TRAILER,
                    pvBuffer: tail.as_mut_ptr().cast(),
                },
                SecBuffer {
                    cbBuffer: 0,
                    BufferType: SECBUFFER_EMPTY,
                    pvBuffer: null_mut(),
                },
            ];
            let description = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 4,
                pBuffers: buffers.as_mut_ptr(),
            };
            // SAFETY: the buffers point into `record`, live across the call.
            let status = unsafe { EncryptMessage(self.context.handle()?, 0, &description, 0) };
            if status != SEC_E_OK {
                return Err(TlsError::Transport {
                    phase: TlsPhase::Write,
                    reason: described(status),
                });
            }
            let length = (buffers[0].cbBuffer + buffers[1].cbBuffer + buffers[2].cbBuffer) as usize;
            record.truncate(length);
            Ok(record)
        }
    }

    /// Tell the context the stream is ending, so that its next token is `close_notify`.
    fn begin_shutdown(&self) -> Result<(), TlsError> {
        let mut kind = SCHANNEL_SHUTDOWN;
        let mut buffer = SecBuffer {
            cbBuffer: size_of::<u32>() as u32,
            BufferType: SECBUFFER_TOKEN,
            pvBuffer: (&raw mut kind).cast(),
        };
        let description = SecBufferDesc {
            ulVersion: SECBUFFER_VERSION,
            cBuffers: 1,
            pBuffers: &raw mut buffer,
        };
        // SAFETY: the context is finished; the token lives across the call.
        unsafe { ApplyControlToken(self.context.handle()?, &description) }.map_err(|error| {
            TlsError::Transport {
                phase: TlsPhase::Write,
                reason: described(error.code()),
            }
        })
    }
}

/// **One call to the client's context after the handshake**: a post-handshake message
/// in (`with_input`: what `inbound` holds, which may be nothing), or `close_notify` out
/// (no input). The token it answers is sent before `deadline`. `inbound` keeps what
/// the context did not take: all of it when the message is incomplete, what
/// `SECBUFFER_EXTRA` names otherwise (and nothing when it names nothing, which is the
/// context having taken it all).
fn client_step(
    records: &mut Records,
    credentials: &Credentials,
    host: &[u16],
    with_input: bool,
    deadline: TlsDeadline,
) -> Result<HRESULT, TlsError> {
    let mut input = [
        SecBuffer {
            cbBuffer: records.inbound.len() as u32,
            BufferType: SECBUFFER_TOKEN,
            pvBuffer: records.inbound.as_mut_ptr().cast(),
        },
        SecBuffer {
            cbBuffer: 0,
            BufferType: SECBUFFER_EMPTY,
            pvBuffer: null_mut(),
        },
    ];
    let input_description = SecBufferDesc {
        ulVersion: SECBUFFER_VERSION,
        cBuffers: 2,
        pBuffers: input.as_mut_ptr(),
    };
    let mut output = [SecBuffer {
        cbBuffer: 0,
        BufferType: SECBUFFER_TOKEN,
        pvBuffer: null_mut(),
    }];
    let mut output_description = SecBufferDesc {
        ulVersion: SECBUFFER_VERSION,
        cBuffers: 1,
        pBuffers: output.as_mut_ptr(),
    };
    let mut handle = *records.context.handle()?;
    let handle_at: *mut SecHandle = &raw mut handle;
    let mut attributes = 0u32;
    // SAFETY: as in the handshake: buffers live across the call, the context is
    // this session's own.
    let status = unsafe {
        InitializeSecurityContextW(
            Some(&raw const credentials.0),
            Some(handle_at.cast_const()),
            Some(host.as_ptr()),
            CLIENT_REQUEST,
            0,
            0,
            with_input.then_some(&raw const input_description),
            0,
            Some(handle_at),
            Some(&raw mut output_description),
            &mut attributes,
            None,
        )
    };
    let token = Allocated(output[0]);
    if with_input && status != SEC_E_INCOMPLETE_MESSAGE {
        records.inbound = extra_of(&input[1], &records.inbound);
    }
    if !token.bytes().is_empty() {
        send_all(&mut records.socket, token.bytes(), deadline)?;
    }
    Ok(status)
}

/// **Hand a TLS 1.3 post-handshake message to the context** (a session ticket, a key
/// update) and carry on until the context is done with it, before `deadline`: the
/// first call with what `inbound` holds after the record that announced it (nothing,
/// often), then more of the socket while the context says the message is incomplete
/// or wants to go on. What follows the message stays in `inbound` for the reads after.
fn continue_negotiation(
    records: &mut Records,
    credentials: &Credentials,
    host: &[u16],
    deadline: TlsDeadline,
) -> Result<(), TlsError> {
    loop {
        match client_step(records, credentials, host, true, deadline)? {
            SEC_E_OK => return Ok(()),
            SEC_I_CONTINUE_NEEDED if !records.inbound.is_empty() => {}
            SEC_I_CONTINUE_NEEDED | SEC_E_INCOMPLETE_MESSAGE => {
                records.read_more_ciphertext(deadline)?
            }
            failure => {
                return Err(TlsError::Transport {
                    phase: deadline.phase,
                    reason: described(failure),
                });
            }
        }
    }
}

/// **A connection after its handshake and its certificate check.**
pub(crate) struct Session {
    records: Records,
    credentials: Credentials,
    host: Vec<u16>,
}

#[cfg(test)]
impl Session {
    /// Whether the handshake settled on TLS 1.3.
    pub(crate) fn negotiated_tls13(&self) -> bool {
        self.records.tls13
    }

    /// How many post-handshake messages the reads handed to the context.
    pub(crate) fn post_handshake_messages(&self) -> usize {
        self.records.post_handshake_messages
    }
}

impl Session {
    pub(crate) fn read_decrypted(
        &mut self,
        _worker: &WorkerCtx,
        out: &mut [u8],
    ) -> Result<usize, TlsError> {
        let deadline = TlsDeadline::ending_after(self.records.io, TlsPhase::Read);
        let credentials = &self.credentials;
        let host = &self.host;
        self.records.read(out, deadline, &mut |records, deadline| {
            if !records.tls13 {
                return Err(TlsError::RenegotiationRefused);
            }
            continue_negotiation(records, credentials, host, deadline)
        })
    }

    pub(crate) fn write_all(&mut self, _worker: &WorkerCtx, data: &[u8]) -> Result<(), TlsError> {
        let deadline = TlsDeadline::ending_after(self.records.io, TlsPhase::Write);
        self.records.write_all(data, deadline)
    }

    pub(crate) fn close(mut self, _worker: &WorkerCtx) -> Result<(), TlsError> {
        let deadline = TlsDeadline::ending_after(self.records.io, TlsPhase::Write);
        self.records.begin_shutdown()?;
        match client_step(
            &mut self.records,
            &self.credentials,
            &self.host,
            false,
            deadline,
        )? {
            SEC_E_OK | SEC_I_CONTEXT_EXPIRED => Ok(()),
            failure => Err(TlsError::Transport {
                phase: TlsPhase::Write,
                reason: described(failure),
            }),
        }
    }
}

/// **The server's side of a loopback test** (`loopback_server::tls`): Schannel's
/// accepting half over an accepted socket, with the test certificate.
#[cfg(any(test, feature = "trust-harness"))]
pub(crate) mod server {
    use std::net::TcpStream;
    use std::ptr::null_mut;
    use std::time::Duration;

    use windows::Win32::Foundation::{
        SEC_E_INCOMPLETE_MESSAGE, SEC_E_OK, SEC_I_CONTEXT_EXPIRED, SEC_I_CONTINUE_NEEDED,
    };
    use windows::Win32::Security::Authentication::Identity::{
        ASC_REQ_ALLOCATE_MEMORY, ASC_REQ_CONFIDENTIALITY, ASC_REQ_EXTENDED_ERROR, ASC_REQ_FLAGS,
        ASC_REQ_REPLAY_DETECT, ASC_REQ_SEQUENCE_DETECT, ASC_REQ_STREAM, AcceptSecurityContext,
        SECBUFFER_ALERT, SECBUFFER_EMPTY, SECBUFFER_TOKEN, SECBUFFER_VERSION, SECPKG_CRED_INBOUND,
        SecBuffer, SecBufferDesc,
    };
    use windows::Win32::Security::Credentials::SecHandle;
    use windows::Win32::Security::Cryptography::CERT_CONTEXT;

    use super::{
        Allocated, Context, Credentials, Records, TlsDeadline, TlsError, TlsPhase, acquire,
        described, extra_of, receive_more, send_all,
    };

    const SERVER_REQUEST: ASC_REQ_FLAGS = ASC_REQ_FLAGS(
        ASC_REQ_SEQUENCE_DETECT.0
            | ASC_REQ_REPLAY_DETECT.0
            | ASC_REQ_CONFIDENTIALITY.0
            | ASC_REQ_ALLOCATE_MEMORY.0
            | ASC_REQ_STREAM.0
            | ASC_REQ_EXTENDED_ERROR.0,
    );

    /// **One accepted TLS session** of a test server.
    pub(crate) struct Accepted {
        records: Records,
        credentials: Credentials,
        /// The handshake's last flight, when the server was asked to hold it: sent in
        /// the same write as the first record of data.
        held: Vec<u8>,
    }

    /// **Accept a TLS handshake** on `socket` with `certificate` (whose private key
    /// the context's properties name), waiting at most `wait` in all. With
    /// `hold_last_flight`, what the context answers on its last turn (a TLS 1.3
    /// server's session tickets) is not sent until the first data goes with it, so a
    /// test can make a client meet the two in one read.
    pub(crate) fn accept(
        mut socket: TcpStream,
        certificate: *mut CERT_CONTEXT,
        wait: Duration,
        hold_last_flight: bool,
    ) -> Result<Accepted, TlsError> {
        let credentials = acquire(SECPKG_CRED_INBOUND, &mut [certificate])?;
        let deadline = TlsDeadline::ending_after(wait, TlsPhase::Handshake);
        let mut context = Context::default();
        let mut inbound = Vec::new();
        let mut first = true;
        let mut need_read = true;
        loop {
            if need_read {
                receive_more(&mut socket, &mut inbound, deadline)?;
            }
            let mut input = [
                SecBuffer {
                    cbBuffer: inbound.len() as u32,
                    BufferType: SECBUFFER_TOKEN,
                    pvBuffer: inbound.as_mut_ptr().cast(),
                },
                SecBuffer {
                    cbBuffer: 0,
                    BufferType: SECBUFFER_EMPTY,
                    pvBuffer: null_mut(),
                },
            ];
            let input_description = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 2,
                pBuffers: input.as_mut_ptr(),
            };
            let mut output = [
                SecBuffer {
                    cbBuffer: 0,
                    BufferType: SECBUFFER_TOKEN,
                    pvBuffer: null_mut(),
                },
                SecBuffer {
                    cbBuffer: 0,
                    BufferType: SECBUFFER_ALERT,
                    pvBuffer: null_mut(),
                },
            ];
            let mut output_description = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 2,
                pBuffers: output.as_mut_ptr(),
            };
            let mut handle = context.0.unwrap_or_default();
            let handle_at: *mut SecHandle = &raw mut handle;
            let mut attributes = 0u32;
            // SAFETY: as the client's: every buffer lives across the call and the
            // context is this loop's own.
            let status = unsafe {
                AcceptSecurityContext(
                    Some(&raw const credentials.0),
                    if first {
                        None
                    } else {
                        Some(handle_at.cast_const())
                    },
                    Some(&raw const input_description),
                    SERVER_REQUEST,
                    0,
                    Some(handle_at),
                    Some(&raw mut output_description),
                    &mut attributes,
                    None,
                )
            };
            if context.0.is_none() && status.0 >= 0 {
                context.0 = Some(handle);
            }
            first = false;
            let token = Allocated(output[0]);
            let _alert = Allocated(output[1]);
            let hold = hold_last_flight && status == SEC_E_OK;
            if !token.bytes().is_empty() && !hold {
                send_all(&mut socket, token.bytes(), deadline)?;
            }
            match status {
                SEC_E_OK => {
                    let leftover = extra_of(&input[1], &inbound);
                    let held = if hold {
                        token.bytes().to_vec()
                    } else {
                        Vec::new()
                    };
                    let records = Records::new(socket, context, leftover, wait)?;
                    return Ok(Accepted {
                        records,
                        credentials,
                        held,
                    });
                }
                SEC_I_CONTINUE_NEEDED => {
                    inbound = extra_of(&input[1], &inbound);
                    need_read = inbound.is_empty();
                }
                SEC_E_INCOMPLETE_MESSAGE => need_read = true,
                failure => {
                    return Err(TlsError::Handshake {
                        reason: described(failure),
                    });
                }
            }
        }
    }

    impl Accepted {
        /// Read at most `out.len()` bytes; `Ok(0)` at the client's `close_notify`.
        pub(crate) fn read(&mut self, out: &mut [u8]) -> Result<usize, TlsError> {
            let deadline = TlsDeadline::ending_after(self.records.io, TlsPhase::Read);
            self.records.read(out, deadline, &mut |_, _| {
                Err(TlsError::RenegotiationRefused)
            })
        }

        /// Send all of `data` (after the held flight, in the same write, if one is
        /// held).
        pub(crate) fn write_all(&mut self, data: &[u8]) -> Result<(), TlsError> {
            let deadline = TlsDeadline::ending_after(self.records.io, TlsPhase::Write);
            if self.held.is_empty() {
                return self.records.write_all(data, deadline);
            }
            let mut bytes = std::mem::take(&mut self.held);
            for piece in data.chunks(self.records.sizes.cbMaximumMessage as usize) {
                bytes.extend(self.records.sealed_record(piece)?);
            }
            send_all(&mut self.records.socket, &bytes, deadline)
        }

        /// **Send records of no data until the client goes**: a peer that keeps a
        /// stream busy and never gives it a byte. Answers how many went.
        pub(crate) fn send_empty_records(&mut self) -> usize {
            let deadline = TlsDeadline::ending_after(self.records.io, TlsPhase::Write);
            let mut sent = 0;
            while let Ok(record) = self.records.sealed_record(&[]) {
                if send_all(&mut self.records.socket, &record, deadline).is_err() {
                    break;
                }
                sent += 1;
            }
            sent
        }

        /// **Send `close_notify`**, leaving the socket open.
        pub(crate) fn close_notify(&mut self) -> Result<(), TlsError> {
            self.records.begin_shutdown()?;
            let mut output = [SecBuffer {
                cbBuffer: 0,
                BufferType: SECBUFFER_TOKEN,
                pvBuffer: null_mut(),
            }];
            let mut output_description = SecBufferDesc {
                ulVersion: SECBUFFER_VERSION,
                cBuffers: 1,
                pBuffers: output.as_mut_ptr(),
            };
            let mut handle = *self.records.context.handle()?;
            let handle_at: *mut SecHandle = &raw mut handle;
            let mut attributes = 0u32;
            // SAFETY: the output lives across the call; the context is this
            // session's.
            let status = unsafe {
                AcceptSecurityContext(
                    Some(&raw const self.credentials.0),
                    Some(handle_at.cast_const()),
                    None,
                    SERVER_REQUEST,
                    0,
                    Some(handle_at),
                    Some(&raw mut output_description),
                    &mut attributes,
                    None,
                )
            };
            let token = Allocated(output[0]);
            if status != SEC_E_OK && status != SEC_I_CONTEXT_EXPIRED {
                return Err(TlsError::Transport {
                    phase: TlsPhase::Write,
                    reason: described(status),
                });
            }
            let deadline = TlsDeadline::ending_after(self.records.io, TlsPhase::Write);
            send_all(&mut self.records.socket, token.bytes(), deadline)
        }
    }
}
