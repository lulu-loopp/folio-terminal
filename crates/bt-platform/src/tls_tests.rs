//! The TLS socket against a TLS server on this machine's loopback (T-05-TLS-SOCKET).
//!
//! Every server is a [`crate::loopback_server::Server`] whose answer puts the system's
//! TLS on the connection as a server ([`crate::loopback_server::tls`]), with a root and
//! a leaf made for the test. No test reaches the network (`docs/CONVENTIONS.md`, D-60):
//! the client is pointed at `localhost` or `127.0.0.1` and at the server's own port.
//!
//! The scripts that need a timeout give the client a short one through [`TlsTimeouts`];
//! the server never waits on a clock of its own, it reads until the client gives up.

use super::{TlsError, TlsPeer, TlsPhase, TlsStream, TlsTimeouts, TlsTrust};

/// **Run `body` on a thread the thread door starts**, with its capability, and hand
/// its answer (or its panic) back: a TLS stream is opened on a worker or not at all.
fn on_a_worker<T: Send + 'static>(
    body: impl FnOnce(&crate::admission::WorkerCtx) -> T + Send + 'static,
) -> T {
    let worker = crate::spawn_at_priority("tls-test-client", crate::ThreadPriority::Normal, body)
        .expect("the thread door starts a thread");
    match worker.join() {
        Ok(answer) => answer,
        Err(panic) => std::panic::resume_unwind(panic),
    }
}

/// The error a socket's failure becomes when it is read through `std::io`.
#[test]
fn an_error_read_through_std_io_keeps_its_kind_and_its_words() {
    let timed_out = TlsError::TimedOut(TlsPhase::Read).into_io_error();
    assert_eq!(timed_out.kind(), std::io::ErrorKind::TimedOut);
    let closed = TlsError::Closed(TlsPhase::Read).into_io_error();
    assert_eq!(closed.kind(), std::io::ErrorKind::UnexpectedEof);
    let refused = TlsError::CertificateRefused {
        reason: "untrusted".to_owned(),
    }
    .into_io_error();
    assert_eq!(refused.kind(), std::io::ErrorKind::Other);
    assert_eq!(
        refused.to_string(),
        "the server's certificate was refused: untrusted"
    );
    let inner = refused
        .into_inner()
        .and_then(|inner| inner.downcast::<TlsError>().ok())
        .expect("the TLS error itself is carried");
    assert!(matches!(*inner, TlsError::CertificateRefused { .. }));
}

/// RED — **a failure to connect says the connection was direct**, because the socket
/// never goes through a proxy and a person behind one has to be told so.
#[test]
fn an_unreachable_server_is_named_as_reached_directly() {
    let message = TlsError::Unreachable {
        host: "imap.example.org".to_owned(),
        port: 993,
        reason: "refused".to_owned(),
    }
    .to_string();
    assert!(
        message.contains("directly") && message.contains("without a proxy"),
        "{message}"
    );
}

/// Off Windows and macOS there is no TLS: refused by name, before any socket.
#[cfg(all(not(windows), not(target_os = "macos")))]
#[test]
fn a_platform_without_system_tls_refuses_by_name() {
    on_a_worker(|worker| {
        let outcome = TlsStream::connect(
            worker,
            TlsPeer {
                host: "localhost",
                port: 993,
            },
            &TlsTrust::System,
            TlsTimeouts::STANDARD,
        );
        assert_eq!(outcome.unwrap_err(), TlsError::Unsupported);
    });
}

#[cfg(any(windows, target_os = "macos"))]
mod against_a_loopback_server {
    use std::io::{BufRead, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::time::Duration;

    use super::{TlsError, TlsPeer, TlsPhase, TlsStream, TlsTimeouts, TlsTrust, on_a_worker};
    use crate::ThreadPriority;
    use crate::loopback_server::tls::{TestIdentity, accept, drain};
    use crate::loopback_server::{Entry, Server, Stop};

    /// The name every test leaf is made for.
    const HOST: &str = "localhost";

    /// **A short deadline** for the scripts about timing out: long enough for a
    /// loopback handshake on a loaded machine to be nowhere near it, short enough
    /// that the test does not wait the product's minute.
    const SHORT: Duration = Duration::from_millis(1500);

    fn server<E: Send + 'static>(
        answer: impl FnMut(&mut TcpStream, &Stop) -> E + Send + 'static,
    ) -> Server<E> {
        Server::start("tls-test-server", ThreadPriority::Normal, answer).expect("a loopback server")
    }

    fn served<E>(record: Vec<Entry<E>>) -> Vec<E> {
        record
            .into_iter()
            .filter_map(|entry| match entry {
                Entry::Served(served) => Some(served),
                _ => None,
            })
            .collect()
    }

    fn peer(host: &str, port: u16) -> TlsPeer<'_> {
        TlsPeer { host, port }
    }

    /// Read a stream until the peer ends it, answering what came and how it ended.
    fn read_to_end(stream: &mut TlsStream<'_>) -> (Vec<u8>, Result<(), TlsError>) {
        let mut out = Vec::new();
        let mut chunk = [0u8; 1000];
        loop {
            match stream.read(&mut chunk) {
                Ok(0) => return (out, Ok(())),
                Ok(count) => {
                    assert!(count <= chunk.len(), "a read is bounded by its buffer");
                    out.extend_from_slice(&chunk[..count]);
                }
                Err(error) => return (out, Err(error)),
            }
        }
    }

    /// The server half of an echo: read `length` bytes, send them back, end with
    /// `close_notify`, and wait for the client's end.
    fn echo(
        connection: &mut TcpStream,
        identity: &TestIdentity,
        length: usize,
    ) -> Result<Vec<u8>, TlsError> {
        let mut session = accept(connection, identity)?;
        let received = session.read_exactly(length)?;
        session.write_all(&received)?;
        session.close_notify()?;
        Ok(received)
    }

    /// RED — **the handshake with a root the client trusts carries bytes both ways,
    /// and the stream ends on the server's `close_notify` as `Ok(0)`.** Bigger than
    /// one record each way, read through a buffer smaller than one, so the record
    /// layer's splitting and its bounded reads are both on the path.
    #[test]
    fn a_handshake_with_a_trusted_root_carries_bytes_both_ways_and_ends_in_order() {
        on_a_worker(|worker| {
            let identity = Arc::new(TestIdentity::for_host(HOST));
            let message: Vec<u8> = (0..100_000u32).map(|index| (index % 251) as u8).collect();
            let length = message.len();
            let script = Arc::clone(&identity);
            let server = server(move |connection, _| echo(connection, &script, length));
            let mut stream = TlsStream::connect(
                worker,
                peer(HOST, server.port()),
                &identity.trust(),
                TlsTimeouts::STANDARD,
            )
            .expect("a handshake under the test root");
            stream.write_all(&message).expect("the message sent");
            let (echoed, ended) = read_to_end(&mut stream);
            assert_eq!(ended, Ok(()), "the stream ended on close_notify");
            assert_eq!(echoed, message, "the server's echo, byte for byte");
            assert_eq!(
                stream.read(&mut [0u8; 8]),
                Ok(0),
                "an ended stream stays ended"
            );
            drop(stream);
            let served = served(server.stop());
            assert_eq!(served.len(), 1);
            assert_eq!(served[0].as_ref().map(Vec::len), Ok(length));
        });
    }

    /// RED — **a certificate the system does not trust is refused, with the system's
    /// reason, and the client sends nothing under it.** The same leaf as above, under
    /// the system's own roots, where the test root is not.
    ///
    /// MUTATION: skip the certificate check (the plant).
    #[test]
    fn a_certificate_the_system_does_not_trust_is_refused_with_its_reason() {
        on_a_worker(|worker| {
            let identity = Arc::new(TestIdentity::for_host(HOST));
            let script = Arc::clone(&identity);
            let server = server(move |connection, _| {
                let mut session = accept(connection, &script)?;
                let mut chunk = [0u8; 64];
                session.read(&mut chunk)
            });
            let outcome = TlsStream::connect(
                worker,
                peer(HOST, server.port()),
                &TlsTrust::System,
                TlsTimeouts::STANDARD,
            )
            .map(|mut stream| stream.write_all(b"a secret"));
            let Err(TlsError::CertificateRefused { reason }) = outcome else {
                panic!("an untrusted root is a refused certificate, not {outcome:?}");
            };
            assert!(
                !reason.trim().is_empty(),
                "the refusal carries the system's reason"
            );
            let served = served(server.stop());
            assert_eq!(served.len(), 1);
            assert!(
                !matches!(served[0], Ok(count) if count > 0),
                "the server read nothing under the refused certificate: {:?}",
                served[0]
            );
        });
    }

    /// RED — **a certificate for another name is refused**: the test root is trusted
    /// and the leaf is for `localhost`, and the client asked for `127.0.0.1`.
    ///
    /// MUTATION: skip the certificate check (the plant).
    #[test]
    fn a_certificate_for_another_name_is_refused_with_its_reason() {
        on_a_worker(|worker| {
            let identity = Arc::new(TestIdentity::for_host(HOST));
            let script = Arc::clone(&identity);
            let server = server(move |connection, _| accept(connection, &script).map(|_| ()));
            let outcome = TlsStream::connect(
                worker,
                peer("127.0.0.1", server.port()),
                &identity.trust(),
                TlsTimeouts::STANDARD,
            );
            let Err(TlsError::CertificateRefused { reason }) = outcome else {
                panic!("a leaf for another name is a refused certificate, not {outcome:?}");
            };
            assert!(
                !reason.trim().is_empty(),
                "the refusal carries the system's reason"
            );
            drop(server.stop());
        });
    }

    /// The server half of `STARTTLS`: a greeting, the command, a go-ahead (and, when
    /// asked, bytes after it that no server may send), then TLS.
    fn starttls(
        connection: &mut TcpStream,
        identity: &TestIdentity,
        injected: &[u8],
    ) -> Result<Vec<u8>, TlsError> {
        let failure = |error: std::io::Error| TlsError::Transport {
            phase: TlsPhase::Plaintext,
            reason: error.to_string(),
        };
        connection.write_all(b"220 ready\r\n").map_err(failure)?;
        let mut line = String::new();
        std::io::BufReader::new(&mut *connection)
            .read_line(&mut line)
            .map_err(failure)?;
        if line != "STARTTLS\r\n" {
            return Err(TlsError::Refused { reason: line });
        }
        let mut answer = b"220 go ahead\r\n".to_vec();
        answer.extend_from_slice(injected);
        connection.write_all(&answer).map_err(failure)?;
        echo(connection, identity, 5)
    }

    /// The client half of `STARTTLS`: read the greeting, ask, read the go-ahead.
    fn ask_for_tls(plaintext: &mut super::super::TlsPlaintext<'_>) -> Result<(), TlsError> {
        let mut greeting = String::new();
        plaintext
            .read_line(&mut greeting)
            .map_err(|error| TlsError::Refused {
                reason: error.to_string(),
            })?;
        assert_eq!(greeting, "220 ready\r\n");
        plaintext
            .write_all(b"STARTTLS\r\n")
            .map_err(|error| TlsError::Refused {
                reason: error.to_string(),
            })?;
        let mut answer = String::new();
        plaintext
            .read_line(&mut answer)
            .map_err(|error| TlsError::Refused {
                reason: error.to_string(),
            })?;
        if answer.starts_with("220") {
            Ok(())
        } else {
            Err(TlsError::Refused { reason: answer })
        }
    }

    /// RED — **an upgrade speaks in the clear, then hands shake on the same
    /// connection**, and what follows is the encrypted stream.
    #[test]
    fn an_upgrade_speaks_in_the_clear_then_hands_shake() {
        on_a_worker(|worker| {
            let identity = Arc::new(TestIdentity::for_host(HOST));
            let script = Arc::clone(&identity);
            let server = server(move |connection, _| starttls(connection, &script, b""));
            let mut stream = TlsStream::connect_upgrading(
                worker,
                peer(HOST, server.port()),
                &identity.trust(),
                TlsTimeouts::STANDARD,
                ask_for_tls,
            )
            .expect("STARTTLS, then a handshake under the test root");
            stream.write_all(b"hello").expect("sent under TLS");
            let (echoed, ended) = read_to_end(&mut stream);
            assert_eq!((echoed.as_slice(), ended), (&b"hello"[..], Ok(())));
            drop(stream);
            let served = served(server.stop());
            assert_eq!(served, vec![Ok(b"hello".to_vec())]);
        });
    }

    /// RED — **bytes the server sends after its go-ahead and before the handshake are
    /// refused**, never taken for the start of the encrypted stream (the injection of
    /// CVE-2011-0411: a command answered in the clear that the client would read as
    /// if TLS had carried it).
    ///
    /// MUTATION: drop the check of what the dialogue left unread (the plant).
    #[test]
    fn plaintext_sent_before_the_handshake_is_refused() {
        on_a_worker(|worker| {
            let identity = Arc::new(TestIdentity::for_host(HOST));
            let script = Arc::clone(&identity);
            let server = server(move |connection, _| {
                let outcome = starttls(connection, &script, b"250 injected\r\n");
                drain(connection);
                outcome
            });
            let outcome = TlsStream::connect_upgrading(
                worker,
                peer(HOST, server.port()),
                &identity.trust(),
                TlsTimeouts::STANDARD,
                ask_for_tls,
            );
            assert_eq!(outcome.unwrap_err(), TlsError::PlaintextBeforeHandshake);
            drop(server.stop());
        });
    }

    /// RED — **a dialogue that does not get its go-ahead ends the connection with
    /// its own error**, and no stream exists to carry on in the clear.
    #[test]
    fn a_refused_upgrade_is_the_dialogues_error_and_no_stream() {
        on_a_worker(|worker| {
            let server = server(|connection, _| {
                let _ = connection.write_all(b"220 ready\r\n");
                let mut line = String::new();
                let _ = std::io::BufReader::new(&mut *connection).read_line(&mut line);
                let _ = connection.write_all(b"454 TLS not available\r\n");
                drain(connection)
            });
            let outcome = TlsStream::connect_upgrading(
                worker,
                peer(HOST, server.port()),
                &TlsTrust::System,
                TlsTimeouts::STANDARD,
                ask_for_tls,
            );
            assert_eq!(
                outcome.unwrap_err(),
                TlsError::Refused {
                    reason: "454 TLS not available\r\n".to_owned()
                }
            );
            drop(server.stop());
        });
    }

    /// RED — **a peer that closes before the handshake is done is a closed
    /// connection**, named in its phase.
    #[test]
    fn a_peer_that_closes_during_the_handshake_is_closed() {
        on_a_worker(|worker| {
            let server = server(|_, _| ());
            let outcome = TlsStream::connect(
                worker,
                peer(HOST, server.port()),
                &TlsTrust::System,
                TlsTimeouts::STANDARD,
            );
            assert!(
                matches!(
                    outcome,
                    Err(TlsError::Closed(TlsPhase::Handshake) | TlsError::Handshake { .. })
                ),
                "{outcome:?}"
            );
            drop(server.stop());
        });
    }

    /// RED — **a stream the peer drops without `close_notify`**: the bytes that came
    /// are kept, and the end is the platform's reading of it. Schannel tells the two
    /// ends apart and this is [`TlsError::Closed`]; Network.framework hands both back
    /// as the end of the stream, measured here, so on macOS it is `Ok(0)` — the
    /// limit `macos_tls.rs` states, and the reason a mail protocol's own end (a
    /// tagged `LOGOUT`, a `221`) is what ticket 12 reads as the end of a session.
    #[test]
    fn a_stream_dropped_without_close_notify_ends_as_the_platform_reads_it() {
        on_a_worker(|worker| {
            let identity = Arc::new(TestIdentity::for_host(HOST));
            let script = Arc::clone(&identity);
            let server = server(move |connection, _| {
                let mut session = accept(connection, &script)?;
                session.write_all(b"partial")
                // The answer returns and the server ends the socket with no alert.
            });
            let mut stream = TlsStream::connect(
                worker,
                peer(HOST, server.port()),
                &identity.trust(),
                TlsTimeouts::STANDARD,
            )
            .expect("a handshake under the test root");
            let (came, ended) = read_to_end(&mut stream);
            assert_eq!(came, b"partial");
            let platform_reading = if cfg!(target_os = "macos") {
                Ok(())
            } else {
                Err(TlsError::Closed(TlsPhase::Read))
            };
            assert_eq!(ended, platform_reading);
            assert_eq!(
                stream.read(&mut [0u8; 8]),
                platform_reading.map(|()| 0),
                "the stream's end is answered again"
            );
            drop(stream);
            drop(server.stop());
        });
    }

    /// RED — **a server that never answers the hello times the handshake out.**
    #[test]
    fn a_silent_server_times_the_handshake_out() {
        on_a_worker(|worker| {
            let server = server(|connection, _| drain(connection));
            let outcome = TlsStream::connect(
                worker,
                peer(HOST, server.port()),
                &TlsTrust::System,
                TlsTimeouts {
                    handshake: SHORT,
                    ..TlsTimeouts::STANDARD
                },
            );
            assert_eq!(
                outcome.unwrap_err(),
                TlsError::TimedOut(TlsPhase::Handshake)
            );
            drop(server.stop());
        });
    }

    /// RED — **a stream that goes silent times a read out**, and the stream is done.
    #[test]
    fn a_silent_stream_times_a_read_out() {
        on_a_worker(|worker| {
            let identity = Arc::new(TestIdentity::for_host(HOST));
            let script = Arc::clone(&identity);
            let server = server(move |connection, _| {
                let session = accept(connection, &script);
                drain(connection);
                session.map(|_| ())
            });
            let mut stream = TlsStream::connect(
                worker,
                peer(HOST, server.port()),
                &identity.trust(),
                TlsTimeouts {
                    io: SHORT,
                    ..TlsTimeouts::STANDARD
                },
            )
            .expect("a handshake under the test root");
            assert_eq!(
                stream.read(&mut [0u8; 8]),
                Err(TlsError::TimedOut(TlsPhase::Read))
            );
            assert_eq!(
                stream.write_all(b"late"),
                Err(TlsError::TimedOut(TlsPhase::Read)),
                "a timed-out stream answers its failure again"
            );
            drop(stream);
            let served = served(server.stop());
            assert_eq!(served, vec![Ok(())]);
        });
    }

    /// RED — **a port nobody listens on is unreachable**, and the error says the
    /// connection was a direct one.
    #[test]
    fn a_port_nobody_listens_on_is_unreachable() {
        on_a_worker(|worker| {
            let port = std::net::TcpListener::bind("127.0.0.1:0")
                .and_then(|listener| listener.local_addr())
                .expect("a free port")
                .port();
            let outcome = TlsStream::connect(
                worker,
                peer("127.0.0.1", port),
                &TlsTrust::System,
                TlsTimeouts::STANDARD,
            );
            let Err(error @ TlsError::Unreachable { .. }) = outcome else {
                panic!("a refused connection is unreachable, not {outcome:?}");
            };
            assert!(error.to_string().contains("without a proxy"), "{error}");
        });
    }
}
