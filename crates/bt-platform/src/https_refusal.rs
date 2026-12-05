//! **Why one `GET` brought back no body** (0.5.0 T-05-ICS-READER), shared by the three arms of
//! [`crate::http::https_get`] the way [`crate::https_download`] is shared by the download's.
//!
//! The update check reads the refusal as a sentence for its log and nothing else, and its
//! `Display` is the sentence each arm wrote before this type existed, word for word. The calendar
//! reader (plan ticket 16) is the caller that needs more than a sentence: a calendar's *Test*
//! says whether the server **answered and refused** the address (a `404` for an address that was
//! reset, a `401`, a `403`), whether a body came back that **cannot be taken** (past the cap, not
//! text), or whether **nothing answered** at all — and it says it from the kind, never from the
//! words, because the words of the no-answer case can carry the address (macOS composes the URL
//! into its own sentences), and a calendar's address is a secret.

use std::fmt;

/// **Why [`crate::http::https_get`] returned no body.** Three kinds, each the same on every arm.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HttpsRefusal {
    /// **The server answered**, with a status other than `200` — a redirect the policy would not
    /// follow included (the `30x` itself is the answer then).
    Status(u32),
    /// **A `200` whose body was not taken**: it passed the request's cap, or it is not UTF-8.
    /// The sentence names which, and never quotes the body.
    Body(String),
    /// **No answer**: the name did not resolve, the connection or its TLS failed, a phase timed
    /// out, the budget ran out, or the system refused the request before it was sent. The
    /// system's own sentence, for a log — and possibly with the address in it.
    NoAnswer(String),
}

impl fmt::Display for HttpsRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Status(status) => write!(f, "the server answered {status}"),
            Self::Body(why) | Self::NoAnswer(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for HttpsRefusal {}

#[cfg(test)]
mod tests {
    use super::HttpsRefusal;

    /// RED — **the sentences are the ones the arms wrote before the kinds**, so the update
    /// check's log reads the same.
    ///
    /// MUTATION: write the status as `HTTP {status}`, and this names it.
    #[test]
    fn each_kind_says_the_sentence_the_arms_always_said() {
        assert_eq!(
            HttpsRefusal::Status(404).to_string(),
            "the server answered 404"
        );
        assert_eq!(
            HttpsRefusal::Body("the body is not text".to_owned()).to_string(),
            "the body is not text"
        );
        assert_eq!(
            HttpsRefusal::NoAnswer("WinHttpSendRequest: refused".to_owned()).to_string(),
            "WinHttpSendRequest: refused"
        );
    }
}
