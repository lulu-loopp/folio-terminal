//! **A TLS server's side of a loopback connection, for tests of [`crate::tls`]**
//! (T-05-TLS-SOCKET).
//!
//! A [`super::Server`]'s `answer` is handed an accepted `TcpStream`; this module puts the
//! system's TLS on it, as a server, with a certificate made for the test: a root and a
//! leaf for one host name, valid from an hour ago to a day from now, made in the test
//! with keys that are the test's own and installed in no trust store. A client trusts
//! that root only when the test says so ([`TestIdentity::trust`]); under the system's
//! trust the same certificate is refused, which is what the refusal tests stand on.
//!
//! The server is the other half of the same system's TLS on Windows (Schannel's
//! accepting side) and Secure Transport on macOS (`macos_loopback_tls.rs`): a socket
//! the server owns, so that a script can speak in the clear before the handshake
//! (`STARTTLS`), drop the connection without `close_notify`, or stay silent.
//!
//! Tests only, as the server is.

use std::io::Read;
use std::net::TcpStream;
use std::time::Duration;

use crate::tls::{TlsError, TlsTrust};

/// **How long a test server waits for a client** in a handshake, a read or a write — a
/// guard against a client that never comes, never a script's own timing.
pub const SERVER_PATIENCE: Duration = Duration::from_secs(30);

/// **A test root and a leaf for one host name**, with the leaf's key.
pub struct TestIdentity {
    inner: arm::Identity,
}

impl TestIdentity {
    /// A new root and a leaf for `host` (a DNS name), made now.
    ///
    /// # Panics
    ///
    /// When the system cannot make the keys or the certificates.
    #[must_use]
    pub fn for_host(host: &str) -> Self {
        Self {
            inner: arm::Identity::for_host(host),
        }
    }

    /// The trust a client of this server's tests is given: this root alone.
    #[must_use]
    pub fn trust(&self) -> TlsTrust {
        TlsTrust::TestRoot(self.inner.root().to_vec())
    }
}

/// **One TLS session a test server accepted.**
pub struct TestSession(arm::Session);

/// **Accept a TLS handshake** on a connection a [`super::Server`] handed its answer.
///
/// # Errors
///
/// The handshake's failure, as the client side would name it.
///
/// # Panics
///
/// When the connection cannot be duplicated.
pub fn accept(connection: &TcpStream, identity: &TestIdentity) -> Result<TestSession, TlsError> {
    let socket = connection
        .try_clone()
        .expect("a second handle on the connection being served");
    arm::accept(socket, &identity.inner, false).map(TestSession)
}

/// **Accept a TLS handshake and hold its last flight** until the first data goes
/// with it, in one write: on Windows a TLS 1.3 server's session tickets, so that a
/// client meets a post-handshake message and data in one read. Secure Transport's
/// server speaks TLS 1.2 and has no such flight: there this is [`accept`].
///
/// # Errors
///
/// As [`accept`].
///
/// # Panics
///
/// As [`accept`].
pub fn accept_holding_last_flight(
    connection: &TcpStream,
    identity: &TestIdentity,
) -> Result<TestSession, TlsError> {
    let socket = connection
        .try_clone()
        .expect("a second handle on the connection being served");
    arm::accept(socket, &identity.inner, true).map(TestSession)
}

impl TestSession {
    /// Read at most `out.len()` bytes; `Ok(0)` at the client's `close_notify`.
    ///
    /// # Errors
    ///
    /// The record layer's failure.
    pub fn read(&mut self, out: &mut [u8]) -> Result<usize, TlsError> {
        self.0.read(out)
    }

    /// **Read until `out` holds `length` bytes** or the client stops sending.
    ///
    /// # Errors
    ///
    /// The record layer's failure.
    pub fn read_exactly(&mut self, length: usize) -> Result<Vec<u8>, TlsError> {
        let mut out = Vec::with_capacity(length);
        let mut chunk = vec![0u8; 4096];
        while out.len() < length {
            let want = (length - out.len()).min(chunk.len());
            let count = self.0.read(&mut chunk[..want])?;
            if count == 0 {
                break;
            }
            out.extend_from_slice(&chunk[..count]);
        }
        Ok(out)
    }

    /// Send all of `data`.
    ///
    /// # Errors
    ///
    /// The record layer's failure.
    pub fn write_all(&mut self, data: &[u8]) -> Result<(), TlsError> {
        self.0.write_all(data)
    }

    /// **Send `close_notify`**, leaving the socket to the server's own close.
    ///
    /// # Errors
    ///
    /// The failure to send the alert.
    pub fn close_notify(&mut self) -> Result<(), TlsError> {
        self.0.close_notify()
    }

    /// **Send records of no data until the client goes**, answering how many went:
    /// a stream kept busy that never yields a byte (Schannel's accepting side; Secure
    /// Transport sends no empty record).
    #[cfg(windows)]
    pub fn send_empty_records(&mut self) -> usize {
        self.0.send_empty_records()
    }
}

/// **Read a connection until its client ends it** (or resets it), answering how many
/// bytes came: a server that says nothing and waits for the client to give up.
pub fn drain(connection: &mut TcpStream) -> usize {
    let mut total = 0;
    let mut chunk = [0u8; 4096];
    loop {
        match connection.read(&mut chunk) {
            Ok(0) | Err(_) => return total,
            Ok(count) => total += count,
        }
    }
}

/// Schannel's accepting side, with a certificate made by the trust harness.
#[cfg(windows)]
mod arm {
    use std::net::TcpStream;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use windows::Win32::Security::Cryptography::{
        CERT_CONTEXT, CERT_KEY_PROV_INFO_PROP_ID, CRYPT_KEY_FLAGS, CRYPT_KEY_PROV_INFO,
        CertCreateCertificateContext, CertFreeCertificateContext,
        CertSetCertificateContextProperty, MS_KEY_STORAGE_PROVIDER, X509_ASN_ENCODING,
    };
    use windows::core::PWSTR;

    use super::SERVER_PATIENCE;
    use crate::tls::TlsError;
    use crate::tls::arm::server;
    use crate::trust_harness::world::{DAY, Key, Made, Spec, der, issue, issue_keyed, now};

    /// `id-kp-serverAuth`.
    const SERVER_AUTH: &str = "1.3.6.1.5.5.7.3.1";
    /// `id-ce-subjectAltName`.
    const SUBJECT_ALT_NAME: &str = "2.5.29.17";
    /// An hour, in `FILETIME` ticks.
    const HOUR: u64 = DAY / 24;

    /// One more key name per identity in this process.
    static MADE: AtomicUsize = AtomicUsize::new(0);

    pub(super) struct Identity {
        root: Made,
        /// Held for its key, which the context's property names.
        _leaf: Made,
        context: *mut CERT_CONTEXT,
    }

    // SAFETY: the context is a certificate context this identity made and frees;
    // CryptoAPI's contexts are safe to read from any thread, and nothing here
    // writes it after `for_host`.
    unsafe impl Send for Identity {}
    // SAFETY: as above.
    unsafe impl Sync for Identity {}

    impl Identity {
        pub(super) fn for_host(host: &str) -> Self {
            let at = now();
            let serial = 1 + MADE.fetch_add(1, Ordering::Relaxed) as u64;
            let root = issue(
                &Spec {
                    subject: "CN=Folio TLS Test Root",
                    serial: serial << 8,
                    not_before: at - HOUR,
                    not_after: at + DAY,
                    ca: true,
                    usages: &[],
                    critical_usages: false,
                    crl_url: None,
                },
                None,
            );
            let name = format!("folio-tls-test-{}-{serial}-{at}", std::process::id());
            let alternative = der(0x30, &der(0x82, host.as_bytes()));
            let leaf = issue_keyed(
                &Spec {
                    subject: &format!("CN={host}"),
                    serial: (serial << 8) | 1,
                    not_before: at - HOUR,
                    not_after: at + DAY,
                    ca: false,
                    usages: &[SERVER_AUTH],
                    critical_usages: false,
                    crl_url: None,
                },
                Some(&root),
                Key::named(&name),
                &[(SUBJECT_ALT_NAME, alternative)],
            );
            // SAFETY: a context made from the leaf's bytes, freed on drop.
            let context = unsafe { CertCreateCertificateContext(X509_ASN_ENCODING, &leaf.der) };
            assert!(!context.is_null(), "a context for the test leaf");
            let mut container = leaf
                .key
                .name()
                .expect("the leaf's key is a named one")
                .to_vec();
            // SAFETY: the constant is a NUL-terminated wide string literal.
            let mut provider: Vec<u16> = unsafe { MS_KEY_STORAGE_PROVIDER.as_wide() }
                .iter()
                .copied()
                .chain(std::iter::once(0))
                .collect();
            let information = CRYPT_KEY_PROV_INFO {
                pwszContainerName: PWSTR(container.as_mut_ptr()),
                pwszProvName: PWSTR(provider.as_mut_ptr()),
                dwProvType: 0,
                dwFlags: CRYPT_KEY_FLAGS(0),
                cProvParam: 0,
                rgProvParam: std::ptr::null_mut(),
                dwKeySpec: 0,
            };
            // SAFETY: the context is live; the property's strings live across the
            // call and are copied into the context.
            unsafe {
                CertSetCertificateContextProperty(
                    context,
                    CERT_KEY_PROV_INFO_PROP_ID,
                    0,
                    Some((&raw const information).cast()),
                )
            }
            .expect("the leaf's key named on its context");
            Self {
                root,
                _leaf: leaf,
                context,
            }
        }

        pub(super) fn root(&self) -> &[u8] {
            &self.root.der
        }
    }

    impl Drop for Identity {
        fn drop(&mut self) {
            // SAFETY: made in `for_host`, freed once.
            unsafe {
                let _ = CertFreeCertificateContext(Some(self.context.cast_const()));
            }
        }
    }

    pub(super) struct Session(server::Accepted);

    pub(super) fn accept(
        socket: TcpStream,
        identity: &Identity,
        hold_last_flight: bool,
    ) -> Result<Session, TlsError> {
        server::accept(socket, identity.context, SERVER_PATIENCE, hold_last_flight).map(Session)
    }

    impl Session {
        pub(super) fn read(&mut self, out: &mut [u8]) -> Result<usize, TlsError> {
            self.0.read(out)
        }

        pub(super) fn write_all(&mut self, data: &[u8]) -> Result<(), TlsError> {
            self.0.write_all(data)
        }

        pub(super) fn close_notify(&mut self) -> Result<(), TlsError> {
            self.0.close_notify()
        }

        pub(super) fn send_empty_records(&mut self) -> usize {
            self.0.send_empty_records()
        }
    }
}

#[cfg(target_os = "macos")]
#[path = "macos_loopback_tls.rs"]
mod arm;

/// No server where there is no TLS: an identity cannot be made.
#[cfg(all(not(windows), not(target_os = "macos")))]
mod arm {
    use std::net::TcpStream;

    use crate::tls::TlsError;

    pub(super) enum Identity {}

    pub(super) enum Session {}

    impl Identity {
        pub(super) fn for_host(_host: &str) -> Self {
            panic!("a TLS test identity is made on Windows and macOS only")
        }

        pub(super) fn root(&self) -> &[u8] {
            match *self {}
        }
    }

    pub(super) fn accept(
        _socket: TcpStream,
        identity: &Identity,
        _hold_last_flight: bool,
    ) -> Result<Session, TlsError> {
        match *identity {}
    }

    impl Session {
        pub(super) fn read(&mut self, _out: &mut [u8]) -> Result<usize, TlsError> {
            match *self {}
        }

        pub(super) fn write_all(&mut self, _data: &[u8]) -> Result<(), TlsError> {
            match *self {}
        }

        pub(super) fn close_notify(&mut self) -> Result<(), TlsError> {
            match *self {}
        }
    }
}
