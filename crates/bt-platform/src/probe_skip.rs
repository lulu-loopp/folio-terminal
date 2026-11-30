//! **How a test that cannot run where it is says so** (0.4.11 plan row 8,
//! T-IGNORED-PROBES-IN-SESSION-0).
//!
//! The once-per-release `cargo test -p bt-platform -- --ignored --nocapture` runs
//! on the build box's ssh login, which is session 0: no desktop compositor, no
//! interactive desktop, no guest harness, and whatever release page GitHub holds
//! that day. A probe that needs one of those and does not find it is not a
//! failure of the code it measures, and a panic is the wrong way to say so — it
//! reads as a red row and, for the WebView2 probes, used to take the whole test
//! binary down with it.
//!
//! So such a probe returns early and prints one line, the house's spelling for an
//! environment-bound test that did not run (`exclusive_create_tests`,
//! `palette_index`): `SKIPPED <the test's path>: <why, naming what was missing>`.
//! libtest still counts the test as passed, so the run's summary is read together
//! with these lines: the run-book's G6 row is "N ran, M skipped with reasons",
//! counted by `SKIPPED` lines. A probe prints this only for a condition it can
//! name; anything it cannot name stays a failure.

/// The line a skip prints, for `test` and `reason`.
pub(crate) fn skip_line(test: &str, reason: &str) -> String {
    format!("SKIPPED {test}: {reason}")
}

/// **Say that the running test did not run, and why** — on standard error, which
/// is the test's own output (shown under `--nocapture`, kept with a failure's
/// output otherwise).
///
/// The test is named by its thread: libtest runs every test on a thread named
/// after the test's path, whatever `--test-threads` says.
pub(crate) fn skipped(reason: &str) {
    let thread = std::thread::current();
    let test = thread
        .name()
        .expect("libtest names each test's thread after the test");
    eprintln!("{}", skip_line(test, reason));
}

#[cfg(test)]
mod tests {
    use super::skip_line;

    /// RED (0.4.11 plan row 8) — **a skip names the test and its reason on one
    /// line that starts with `SKIPPED`**, the word the run-book counts, and the
    /// thread libtest runs a test on is named after that test.
    ///
    /// MUTATION: drop the reason from `skip_line` and the first assertion fails.
    #[test]
    fn a_skip_names_the_test_and_its_reason() {
        assert_eq!(
            skip_line("a::b", "no desktop compositor"),
            "SKIPPED a::b: no desktop compositor"
        );
        assert_eq!(
            std::thread::current().name(),
            Some("probe_skip::tests::a_skip_names_the_test_and_its_reason"),
            "the name `skipped` prints is the test's own"
        );
    }
}
