//! The macOS arm's own decisions, made on values: what a read answers when a receive
//! brings bytes and an error together, and what the dialogue keeps of plaintext that
//! arrives while nobody reads it.

use super::{
    DOMAIN_POSIX, ECONNRESET, Failure, PLAINTEXT_CEILING, Received, State, answer_of_receive,
};
use crate::tls::{TlsError, TlsPhase};

fn reset() -> Failure {
    Failure {
        domain: DOMAIN_POSIX,
        code: ECONNRESET,
        words: "connection reset by peer".to_owned(),
    }
}

fn timed_out() -> Failure {
    Failure {
        domain: DOMAIN_POSIX,
        code: super::ETIMEDOUT,
        words: "operation timed out".to_owned(),
    }
}

#[test]
fn bytes_that_come_with_an_error_are_read_and_the_error_is_the_next_answer() {
    let mut out = [0u8; 16];
    let (answer, pending, ended) = answer_of_receive(
        Received {
            bytes: b"A1 OK".to_vec(),
            ended: false,
            failure: Some(timed_out()),
        },
        &mut out,
    );
    assert_eq!(answer.expect("the bytes are the read's"), 5);
    assert_eq!(&out[..5], b"A1 OK");
    assert!(matches!(
        pending,
        Some(TlsError::Transport {
            phase: TlsPhase::Read,
            ..
        })
    ));
    assert!(!ended);
}

#[test]
fn an_error_with_the_last_bytes_and_completion_is_not_a_clean_end() {
    let mut out = [0u8; 16];
    let (answer, pending, ended) = answer_of_receive(
        Received {
            bytes: b"* BYE".to_vec(),
            ended: true,
            failure: Some(reset()),
        },
        &mut out,
    );
    assert_eq!(answer.expect("the bytes are the read's"), 5);
    assert!(matches!(pending, Some(TlsError::Closed(TlsPhase::Read))));
    assert!(
        !ended,
        "an error beats completion: the stream did not end cleanly"
    );
}

#[test]
fn an_error_with_no_bytes_and_completion_is_the_error_not_the_end() {
    let mut out = [0u8; 16];
    let (answer, pending, ended) = answer_of_receive(
        Received {
            bytes: Vec::new(),
            ended: true,
            failure: Some(timed_out()),
        },
        &mut out,
    );
    assert!(matches!(
        answer,
        Err(TlsError::Transport {
            phase: TlsPhase::Read,
            ..
        })
    ));
    assert!(pending.is_none());
    assert!(!ended);
}

#[test]
fn completion_with_no_error_is_the_end() {
    let mut out = [0u8; 16];
    let (answer, pending, ended) = answer_of_receive(
        Received {
            bytes: b"x".to_vec(),
            ended: true,
            failure: None,
        },
        &mut out,
    );
    assert_eq!(answer.expect("the byte is the read's"), 1);
    assert!(pending.is_none());
    assert!(ended);
}

#[test]
fn plaintext_past_the_ceiling_is_refused_as_it_arrives_and_nothing_after_is_kept() {
    let mut state = State::default();
    let line = vec![b'x'; 1000];
    let mut kept = 0;
    // Callback after callback while the dialogue does not read.
    for _ in 0..PLAINTEXT_CEILING / line.len() {
        state.ingest(&line, false);
        kept += line.len();
        assert!(!state.plaintext_overflowed);
        assert_eq!(state.plaintext.len(), kept);
    }
    state.ingest(&line, false);
    assert!(
        state.plaintext_overflowed,
        "the input that would pass the ceiling is refused"
    );
    assert!(state.plaintext.is_empty(), "what was kept is let go");
    state.ingest(b"more", false);
    state.ingest(b"", true);
    assert!(
        state.plaintext.is_empty(),
        "nothing is kept after the refusal"
    );
    assert!(
        !state.plaintext_ended,
        "the refusal is the dialogue's answer, not the end"
    );
    assert!(state.plaintext_overflowed);
}

#[test]
fn plaintext_exactly_at_the_ceiling_is_kept() {
    let mut state = State::default();
    state.ingest(&vec![b'x'; PLAINTEXT_CEILING], false);
    assert!(!state.plaintext_overflowed);
    assert_eq!(state.plaintext.len(), PLAINTEXT_CEILING);
}
