//! **The loopback TLS server on macOS** (`loopback_server::tls`): a test root and a leaf
//! made with keys that live only in this process, and Secure Transport's server side
//! over the accepted `TcpStream`.
//!
//! **Why Secure Transport for the server.** Network.framework owns its sockets, and a
//! test server has to own its socket: to speak in the clear before `STARTTLS`, to drop
//! a connection without `close_notify`, to stay silent. Secure Transport is the
//! system's TLS over a socket the caller reads and writes, which is exactly that. It
//! is deprecated for clients and servers that ship; it serves here only as the other
//! end of a test, it negotiates TLS 1.2 (which the client accepts), and the product
//! never names it.
//!
//! **The certificates.** macOS has no call that writes a certificate, so the two are
//! written here in DER — X.509 v3, ECDSA P-256 with SHA-256 — and signed by
//! `SecKeyCreateSignature` with keys from `SecKeyCreateRandomKey`, which are not
//! permanent and touch no keychain. The leaf carries what the system's TLS policy asks
//! of a server certificate: a subject alternative name, the server-authentication
//! usage, and a validity of a day. The identity (certificate and key together) is
//! made by `SecIdentityCreate`, which Security exports and does not declare in a public
//! header: a test-only call, chosen over a PKCS #12 import because the import's
//! in-memory mode is macOS 15's and this crate's tests run where the product does.

use std::ffi::c_void;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::tls::TlsError;

type CfObject = *const c_void;
type OsStatus = i32;

/// Secure Transport's statuses this server reads.
const NO_ERR: OsStatus = 0;
const SSL_WOULD_BLOCK: OsStatus = -9803;
const SSL_CLOSED_GRACEFUL: OsStatus = -9805;
const SSL_CLOSED_ABORT: OsStatus = -9806;
const SSL_CLOSED_NO_NOTIFY: OsStatus = -9816;

/// `kSSLServerSide`, `kSSLStreamType`.
const SERVER_SIDE: i32 = 0;
const STREAM_TYPE: i32 = 0;

/// `kCFNumberSInt32Type`.
const NUMBER_SINT32: i32 = 3;

type ReadFunction = unsafe extern "C" fn(CfObject, *mut c_void, *mut usize) -> OsStatus;
type WriteFunction = unsafe extern "C" fn(CfObject, *const c_void, *mut usize) -> OsStatus;

#[link(name = "Security", kind = "framework")]
unsafe extern "C" {
    static kSecAttrKeyType: CfObject;
    static kSecAttrKeyTypeECSECPrimeRandom: CfObject;
    static kSecAttrKeySizeInBits: CfObject;
    static kSecKeyAlgorithmECDSASignatureMessageX962SHA256: CfObject;

    fn SecKeyCreateRandomKey(parameters: CfObject, error: *mut CfObject) -> CfObject;
    fn SecKeyCopyPublicKey(key: CfObject) -> CfObject;
    fn SecKeyCopyExternalRepresentation(key: CfObject, error: *mut CfObject) -> CfObject;
    fn SecKeyCreateSignature(
        key: CfObject,
        algorithm: CfObject,
        data: CfObject,
        error: *mut CfObject,
    ) -> CfObject;
    fn SecCertificateCreateWithData(allocator: CfObject, data: CfObject) -> CfObject;
    fn SecIdentityCreate(allocator: CfObject, certificate: CfObject, key: CfObject) -> CfObject;

    fn SSLCreateContext(allocator: CfObject, side: i32, kind: i32) -> CfObject;
    fn SSLSetIOFuncs(context: CfObject, read: ReadFunction, write: WriteFunction) -> OsStatus;
    fn SSLSetConnection(context: CfObject, connection: CfObject) -> OsStatus;
    fn SSLSetCertificate(context: CfObject, certificates: CfObject) -> OsStatus;
    fn SSLHandshake(context: CfObject) -> OsStatus;
    fn SSLRead(
        context: CfObject,
        data: *mut c_void,
        length: usize,
        processed: *mut usize,
    ) -> OsStatus;
    fn SSLWrite(
        context: CfObject,
        data: *const c_void,
        length: usize,
        processed: *mut usize,
    ) -> OsStatus;
    fn SSLClose(context: CfObject) -> OsStatus;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFTypeArrayCallBacks: c_void;
    static kCFTypeDictionaryKeyCallBacks: c_void;
    static kCFTypeDictionaryValueCallBacks: c_void;

    fn CFRelease(object: CfObject);
    fn CFDataCreate(allocator: CfObject, bytes: *const u8, length: isize) -> CfObject;
    fn CFDataGetLength(data: CfObject) -> isize;
    fn CFDataGetBytePtr(data: CfObject) -> *const u8;
    fn CFNumberCreate(allocator: CfObject, kind: i32, value: *const c_void) -> CfObject;
    fn CFArrayCreate(
        allocator: CfObject,
        values: *const CfObject,
        count: isize,
        callbacks: *const c_void,
    ) -> CfObject;
    fn CFDictionaryCreate(
        allocator: CfObject,
        keys: *const CfObject,
        values: *const CfObject,
        count: isize,
        key_callbacks: *const c_void,
        value_callbacks: *const c_void,
    ) -> CfObject;
}

/// A Core Foundation object this file made; released on drop.
struct Cf(CfObject);

// SAFETY: Core Foundation objects are reference-counted thread-safely, and the ones
// held here (keys, certificates, identities, data) are not changed after they are
// made.
unsafe impl Send for Cf {}
// SAFETY: as above.
unsafe impl Sync for Cf {}

impl Cf {
    fn made(object: CfObject, what: &str) -> Self {
        assert!(!object.is_null(), "{what}");
        Self(object)
    }
}

impl Drop for Cf {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: one reference, released once.
            unsafe { CFRelease(self.0) }
        }
    }
}

fn data(bytes: &[u8]) -> Cf {
    // SAFETY: the bytes are copied.
    Cf::made(
        unsafe { CFDataCreate(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize) },
        "a CFData",
    )
}

fn bytes_of(data: &Cf) -> Vec<u8> {
    // SAFETY: a live CFData, read whole.
    unsafe {
        let length = usize::try_from(CFDataGetLength(data.0)).unwrap_or(0);
        std::slice::from_raw_parts(CFDataGetBytePtr(data.0), length).to_vec()
    }
}

// ── DER ─────────────────────────────────────────────────────────────────────

fn der(tag: u8, content: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    let length = content.len();
    if length < 0x80 {
        out.push(length as u8);
    } else {
        let bytes: Vec<u8> = length
            .to_be_bytes()
            .into_iter()
            .skip_while(|&byte| byte == 0)
            .collect();
        out.push(0x80 | bytes.len() as u8);
        out.extend(bytes);
    }
    out.extend_from_slice(content);
    out
}

fn sequence(parts: &[&[u8]]) -> Vec<u8> {
    der(0x30, &parts.concat())
}

/// `ecdsa-with-SHA256`.
const ECDSA_SHA256: &[u8] = &[0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x04, 0x03, 0x02];
/// `id-ecPublicKey`.
const EC_PUBLIC_KEY: &[u8] = &[0x06, 0x07, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
/// `prime256v1`.
const P256: &[u8] = &[0x06, 0x08, 0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x03, 0x01, 0x07];
/// `id-at-commonName`.
const COMMON_NAME: &[u8] = &[0x06, 0x03, 0x55, 0x04, 0x03];
/// `id-ce-basicConstraints`, `id-ce-keyUsage`, `id-ce-extKeyUsage`,
/// `id-ce-subjectAltName`, `id-ce-subjectKeyIdentifier`,
/// `id-ce-authorityKeyIdentifier`.
const BASIC_CONSTRAINTS: &[u8] = &[0x06, 0x03, 0x55, 0x1D, 0x13];
const KEY_USAGE: &[u8] = &[0x06, 0x03, 0x55, 0x1D, 0x0F];
const EXTENDED_KEY_USAGE: &[u8] = &[0x06, 0x03, 0x55, 0x1D, 0x25];
const SUBJECT_ALT_NAME: &[u8] = &[0x06, 0x03, 0x55, 0x1D, 0x11];
const SUBJECT_KEY_ID: &[u8] = &[0x06, 0x03, 0x55, 0x1D, 0x0E];
const AUTHORITY_KEY_ID: &[u8] = &[0x06, 0x03, 0x55, 0x1D, 0x23];
/// `id-kp-serverAuth`.
const SERVER_AUTH: &[u8] = &[0x06, 0x08, 0x2B, 0x06, 0x01, 0x05, 0x05, 0x07, 0x03, 0x01];

fn name(common: &str) -> Vec<u8> {
    let attribute = sequence(&[COMMON_NAME, &der(0x0C, common.as_bytes())]);
    sequence(&[&der(0x31, &attribute)])
}

/// `UTCTime` of a moment in seconds since 1970.
fn utc_time(seconds: u64) -> Vec<u8> {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    // Days to a civil date (Howard Hinnant's algorithm), for the years 2000–2049
    // `UTCTime` can say.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    let text = format!(
        "{:02}{month:02}{day:02}{:02}{:02}{:02}Z",
        year % 100,
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    );
    der(0x17, text.as_bytes())
}

fn extension(oid: &[u8], critical: bool, value: &[u8]) -> Vec<u8> {
    let flag = if critical {
        der(0x01, &[0xFF])
    } else {
        Vec::new()
    };
    sequence(&[oid, &flag, &der(0x04, value)])
}

/// A key pair from the system, in this process only.
struct Pair {
    private: Cf,
    /// The public point, uncompressed.
    point: Vec<u8>,
}

impl Pair {
    fn new() -> Self {
        // SAFETY: a parameter dictionary of two CF values the call reads; the
        // key is new and not permanent (no keychain); the public half is copied.
        unsafe {
            let size: i32 = 256;
            let bits = Cf::made(
                CFNumberCreate(std::ptr::null(), NUMBER_SINT32, (&raw const size).cast()),
                "a CFNumber",
            );
            let keys = [kSecAttrKeyType, kSecAttrKeySizeInBits];
            let values = [kSecAttrKeyTypeECSECPrimeRandom, bits.0];
            let parameters = Cf::made(
                CFDictionaryCreate(
                    std::ptr::null(),
                    keys.as_ptr(),
                    values.as_ptr(),
                    2,
                    (&raw const kCFTypeDictionaryKeyCallBacks).cast(),
                    (&raw const kCFTypeDictionaryValueCallBacks).cast(),
                ),
                "a CFDictionary",
            );
            let mut error: CfObject = std::ptr::null();
            let private = Cf::made(
                SecKeyCreateRandomKey(parameters.0, &mut error),
                "a P-256 key from SecKeyCreateRandomKey",
            );
            let public = Cf::made(SecKeyCopyPublicKey(private.0), "the key's public half");
            let point = Cf::made(
                SecKeyCopyExternalRepresentation(public.0, &mut error),
                "the public point",
            );
            Self {
                private,
                point: bytes_of(&point),
            }
        }
    }

    /// An ECDSA signature (DER) of `message` over SHA-256.
    fn sign(&self, message: &[u8]) -> Vec<u8> {
        let message = data(message);
        let mut error: CfObject = std::ptr::null();
        // SAFETY: a live private key and data; the signature is new.
        let signature = Cf::made(
            unsafe {
                SecKeyCreateSignature(
                    self.private.0,
                    kSecKeyAlgorithmECDSASignatureMessageX962SHA256,
                    message.0,
                    &mut error,
                )
            },
            "an ECDSA signature",
        );
        bytes_of(&signature)
    }

    /// A key identifier: the first twenty bytes of the point's coordinates.
    fn identifier(&self) -> Vec<u8> {
        self.point[1..21].to_vec()
    }
}

/// What a certificate made here is.
struct Spec<'a> {
    subject: &'a str,
    serial: u64,
    from: u64,
    until: u64,
    /// `Some(host)` for a server leaf, `None` for the root.
    host: Option<&'a str>,
}

/// **A certificate** for `spec` and `subject_key`, signed by `issuer` (its name and
/// key).
fn certificate(spec: &Spec<'_>, subject_key: &Pair, issuer: (&str, &Pair)) -> Vec<u8> {
    let version = der(0xA0, &der(0x02, &[2]));
    let mut serial = spec.serial.to_be_bytes().to_vec();
    serial.insert(0, 0);
    let serial = der(0x02, &serial);
    let algorithm = sequence(&[ECDSA_SHA256]);
    let validity = sequence(&[&utc_time(spec.from), &utc_time(spec.until)]);
    let public = sequence(&[
        &sequence(&[EC_PUBLIC_KEY, P256]),
        &der(0x03, &[&[0u8][..], &subject_key.point].concat()),
    ]);
    let mut extensions = vec![
        extension(SUBJECT_KEY_ID, false, &der(0x04, &subject_key.identifier())),
        extension(
            AUTHORITY_KEY_ID,
            false,
            &sequence(&[&der(0x80, &issuer.1.identifier())]),
        ),
    ];
    match spec.host {
        None => {
            extensions.push(extension(
                BASIC_CONSTRAINTS,
                true,
                &sequence(&[&der(0x01, &[0xFF])]),
            ));
            // keyCertSign and cRLSign.
            extensions.push(extension(KEY_USAGE, true, &der(0x03, &[0x01, 0x06])));
        }
        Some(host) => {
            extensions.push(extension(BASIC_CONSTRAINTS, true, &sequence(&[])));
            // digitalSignature.
            extensions.push(extension(KEY_USAGE, true, &der(0x03, &[0x07, 0x80])));
            extensions.push(extension(
                EXTENDED_KEY_USAGE,
                false,
                &sequence(&[SERVER_AUTH]),
            ));
            extensions.push(extension(
                SUBJECT_ALT_NAME,
                false,
                &sequence(&[&der(0x82, host.as_bytes())]),
            ));
        }
    }
    let extensions: Vec<&[u8]> = extensions.iter().map(Vec::as_slice).collect();
    let tbs = sequence(&[
        &version,
        &serial,
        &algorithm,
        &name(issuer.0),
        &validity,
        &name(spec.subject),
        &public,
        &der(0xA3, &sequence(&extensions)),
    ]);
    let signature = issuer.1.sign(&tbs);
    sequence(&[
        &tbs,
        &algorithm,
        &der(0x03, &[&[0u8][..], &signature].concat()),
    ])
}

// ── the identity ────────────────────────────────────────────────────────────

/// One more serial per identity in this process.
static MADE: AtomicU64 = AtomicU64::new(1);

pub(super) struct Identity {
    root: Vec<u8>,
    /// `[identity]`, the array Secure Transport is given.
    certificates: Cf,
}

impl Identity {
    pub(super) fn for_host(host: &str) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after 1970")
            .as_secs();
        let serial = MADE.fetch_add(1, Ordering::Relaxed) << 8;
        let root_key = Pair::new();
        let leaf_key = Pair::new();
        let root_name = "Folio TLS Test Root";
        let root = certificate(
            &Spec {
                subject: root_name,
                serial,
                from: now - 3600,
                until: now + 86_400,
                host: None,
            },
            &root_key,
            (root_name, &root_key),
        );
        let leaf = certificate(
            &Spec {
                subject: host,
                serial: serial | 1,
                from: now - 3600,
                until: now + 86_400,
                host: Some(host),
            },
            &leaf_key,
            (root_name, &root_key),
        );
        let leaf_data = data(&leaf);
        // SAFETY: a certificate from DER bytes, an identity of it and its key, and
        // a one-element array that retains the identity; each released on drop.
        let certificates = unsafe {
            let certificate = Cf::made(
                SecCertificateCreateWithData(std::ptr::null(), leaf_data.0),
                "the test leaf parsed by Security",
            );
            let identity = Cf::made(
                SecIdentityCreate(std::ptr::null(), certificate.0, leaf_key.private.0),
                "an identity of the test leaf and its key",
            );
            Cf::made(
                CFArrayCreate(
                    std::ptr::null(),
                    &identity.0,
                    1,
                    (&raw const kCFTypeArrayCallBacks).cast(),
                ),
                "a CFArray",
            )
        };
        Self { root, certificates }
    }

    pub(super) fn root(&self) -> &[u8] {
        &self.root
    }
}

// ── the server ──────────────────────────────────────────────────────────────

/// Secure Transport's read: fill the whole buffer, or say why not.
unsafe extern "C" fn read_socket(
    connection: CfObject,
    data: *mut c_void,
    length: *mut usize,
) -> OsStatus {
    // SAFETY: `connection` is the boxed stream `accept` handed the context, alive
    // as long as the session; `data` holds `*length` writable bytes.
    let (stream, buffer) = unsafe {
        (
            &mut *connection.cast::<TcpStream>().cast_mut(),
            std::slice::from_raw_parts_mut(data.cast::<u8>(), *length),
        )
    };
    let mut filled = 0;
    let status = loop {
        if filled == buffer.len() {
            break NO_ERR;
        }
        match stream.read(&mut buffer[filled..]) {
            Ok(0) => break SSL_CLOSED_NO_NOTIFY,
            Ok(count) => filled += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break SSL_CLOSED_ABORT,
        }
    };
    // SAFETY: as above.
    unsafe { *length = filled };
    status
}

/// Secure Transport's write: send the whole buffer, or say why not.
unsafe extern "C" fn write_socket(
    connection: CfObject,
    data: *const c_void,
    length: *mut usize,
) -> OsStatus {
    // SAFETY: as `read_socket`'s, for `*length` readable bytes.
    let (stream, buffer) = unsafe {
        (
            &mut *connection.cast::<TcpStream>().cast_mut(),
            std::slice::from_raw_parts(data.cast::<u8>(), *length),
        )
    };
    match stream.write_all(buffer) {
        Ok(()) => NO_ERR,
        Err(_) => {
            // SAFETY: as above.
            unsafe { *length = 0 };
            SSL_CLOSED_ABORT
        }
    }
}

fn failure(status: OsStatus, what: &str) -> TlsError {
    match status {
        SSL_CLOSED_GRACEFUL | SSL_CLOSED_ABORT | SSL_CLOSED_NO_NOTIFY => {
            TlsError::Closed(crate::tls::TlsPhase::Read)
        }
        _ => TlsError::Handshake {
            reason: format!("{what}: OSStatus {status}"),
        },
    }
}

pub(super) struct Session {
    context: Cf,
    /// The stream the context reads and writes through its connection pointer.
    _stream: Box<TcpStream>,
}

// SAFETY: the context and the stream are this session's alone and used by one
// thread at a time (the server's worker).
unsafe impl Send for Session {}

/// Secure Transport's server speaks TLS 1.2 and sends no flight after the
/// handshake, so there is nothing to hold.
pub(super) fn accept(
    socket: TcpStream,
    identity: &Identity,
    _hold_last_flight: bool,
) -> Result<Session, TlsError> {
    let stream = Box::new(socket);
    // SAFETY: a new server context; its connection is the boxed stream, which the
    // session keeps for as long as the context.
    let context = Cf::made(
        unsafe { SSLCreateContext(std::ptr::null(), SERVER_SIDE, STREAM_TYPE) },
        "a Secure Transport context",
    );
    // SAFETY: the context is live; the functions and the connection outlive it.
    unsafe {
        let mut status = SSLSetIOFuncs(context.0, read_socket, write_socket);
        if status == NO_ERR {
            status = SSLSetConnection(context.0, (&raw const *stream).cast());
        }
        if status == NO_ERR {
            status = SSLSetCertificate(context.0, identity.certificates.0);
        }
        if status != NO_ERR {
            return Err(failure(status, "the test server could not be set up"));
        }
        loop {
            match SSLHandshake(context.0) {
                NO_ERR => break,
                SSL_WOULD_BLOCK => {}
                status => return Err(failure(status, "the test server's handshake")),
            }
        }
    }
    Ok(Session {
        context,
        _stream: stream,
    })
}

impl Session {
    pub(super) fn read(&mut self, out: &mut [u8]) -> Result<usize, TlsError> {
        let mut processed = 0usize;
        // SAFETY: a live context; `out` is writable for its length.
        let status = unsafe {
            SSLRead(
                self.context.0,
                out.as_mut_ptr().cast(),
                out.len(),
                &mut processed,
            )
        };
        match status {
            NO_ERR => Ok(processed),
            SSL_CLOSED_GRACEFUL => Ok(processed),
            status => Err(failure(status, "the test server's read")),
        }
    }

    pub(super) fn write_all(&mut self, data: &[u8]) -> Result<(), TlsError> {
        let mut written = 0;
        while written < data.len() {
            let mut processed = 0usize;
            // SAFETY: a live context; the bytes are readable for their length.
            let status = unsafe {
                SSLWrite(
                    self.context.0,
                    data[written..].as_ptr().cast(),
                    data.len() - written,
                    &mut processed,
                )
            };
            if status != NO_ERR {
                return Err(failure(status, "the test server's write"));
            }
            written += processed;
        }
        Ok(())
    }

    pub(super) fn close_notify(&mut self) -> Result<(), TlsError> {
        // SAFETY: a live context.
        match unsafe { SSLClose(self.context.0) } {
            NO_ERR => Ok(()),
            status => Err(failure(status, "the test server's close")),
        }
    }
}
