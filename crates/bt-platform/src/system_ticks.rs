//! **One clock every process of this machine reads alike** (C1; the session-identity note's
//! §2.6): the send stamp a `folio attention` hook puts on its line, and the stamp the window puts on
//! a command start it parses, so that lines sent by different processes of one shell command can
//! be put back in the order they were sent, whatever order the endpoint heard them in.
//!
//! **Not a wall clock and not a duration.** A reading is a count of ticks since an epoch the
//! operating system keeps for the whole machine, comparable between processes and meaningless
//! across a restart of the machine; nothing persists one, and nothing converts one to a time of
//! day. The tick is the platform's own:
//!
//! * **Windows**: `QueryPerformanceCounter`, whose readings Microsoft documents as comparable
//!   across processes, with an uncertainty of one tick between two processes' readings;
//! * **macOS**: `CLOCK_UPTIME_RAW`, in nanoseconds, the clock Apple names as the equivalent of
//!   `mach_absolute_time`;
//! * **another Unix**: `CLOCK_MONOTONIC`, in nanoseconds, which counts from the machine's boot.
//!
//! The one-tick uncertainty is why the reader treats two stamps less than two ticks apart as
//! ambiguous (`bt_workbench::session`'s stamp rules); this module says nothing about order, only
//! what the count is.

/// **The machine's tick count now.** Every process of the machine reads the same counter, so two
/// readings taken by two processes compare (within the platform's one-tick uncertainty). `None`
/// where the operating system answered no reading — a target with no such clock — and a line or a
/// command start with no stamp is one the reader cannot order, which it says rather than guesses.
#[must_use]
pub fn system_ticks() -> Option<u64> {
    read()
}

#[cfg(windows)]
fn read() -> Option<u64> {
    let mut count = 0_i64;
    // SAFETY: `count` is valid writable storage for the one `LARGE_INTEGER` the call writes.
    unsafe { windows::Win32::System::Performance::QueryPerformanceCounter(&raw mut count) }.ok()?;
    u64::try_from(count).ok()
}

#[cfg(unix)]
fn read() -> Option<u64> {
    #[cfg(target_os = "macos")]
    const CLOCK: libc::clockid_t = libc::CLOCK_UPTIME_RAW;
    #[cfg(not(target_os = "macos"))]
    const CLOCK: libc::clockid_t = libc::CLOCK_MONOTONIC;
    let mut time = std::mem::MaybeUninit::<libc::timespec>::zeroed();
    // SAFETY: `time` is valid writable storage for the one `timespec` the call writes.
    if unsafe { libc::clock_gettime(CLOCK, time.as_mut_ptr()) } != 0 {
        return None;
    }
    // SAFETY: a successful call initialised `time`.
    let time = unsafe { time.assume_init() };
    u64::try_from(time.tv_sec)
        .ok()?
        .checked_mul(1_000_000_000)?
        .checked_add(u64::try_from(time.tv_nsec).ok()?)
}

#[cfg(not(any(windows, unix)))]
fn read() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::system_ticks;

    /// RED (C1; the note's §2.6) — **the count only rises**, read after read and across threads:
    /// the reader orders lines by it, and a count that stepped back would put a later line first.
    ///
    /// The rise is awaited, not timed: the test reads until the count moves, with no deadline and
    /// no sleep, so its verdict does not depend on how much time passes.
    ///
    /// MUTATION: `read` answering a constant — the count never moves, and the test watchdog ends
    /// the test red.
    #[test]
    fn the_machines_ticks_only_rise() {
        let system_ticks = || system_ticks().expect("this machine's clock answers");
        let first = system_ticks();
        let mut last = first;
        for _ in 0..1000 {
            let now = system_ticks();
            assert!(now >= last, "{now} after {last}");
            last = now;
        }
        let other = std::thread::spawn(super::system_ticks)
            .join()
            .expect("the reading thread ends")
            .expect("its clock answers too");
        assert!(
            other >= first,
            "another thread's reading is on the same count"
        );
        let risen = std::iter::repeat_with(system_ticks)
            .find(|&now| now > first)
            .expect("an endless reading has no last");
        assert!(risen > first);
    }
}
