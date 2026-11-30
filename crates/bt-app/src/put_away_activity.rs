//! **A put-away run that works holds an activity, so that macOS does not nap it** (0.4.10 plan
//! row 87, part 87c; T-TRAY-87C-MACOS; the coordinator's R14 of 2026-11-12, item 19 of 2026-11-14
//! and R6-R8 of 2026-11-20).
//!
//! App Nap slows an application none of whose windows is on the glass. A run whose last window is
//! put away is that application, and its shells and agents are still writing into their PTYs:
//! napped, the drains that read them run late, and a writer faster than a late drain blocks on a
//! full pipe. So the run holds one activity (`bt_platform::process_activity`) **while a window is
//! put away and work runs** — an agent's turn under way, or a command an integrated shell says is
//! running: the one reader of running work, [`crate::running_work`], which the quit's question
//! reads too (item 19). A put-away run with nothing running holds none: it has nothing to be late
//! for, and App Nap is the system's to give it.
//!
//! **Only while put away** (R7): a shown window that is covered, minimised or hidden with `Cmd+H`
//! is left to App Nap as before this part; the hand check measures that state beside the put-away
//! one, and a later row widens this on a measured stall only.
//!
//! **Only while the work writes** (0.4.11 plan row 15, part (b); T-MACOS-PUT-AWAY-FOLLOW-UPS): the
//! drains are owed promptness while bytes arrive, and a writer blocks on a full pipe only while it
//! writes. Work that has written nothing for [`QUIET`] — an agent waiting at its prompt with no
//! hook heard yet, `sleep`, an editor or an `ssh` left open — is not kept from App Nap: measured on
//! the Mac mini with 0.4.10, a put-away window holding one idle `sleep 900` kept Activity Monitor's
//! App Nap column at No for as long as it ran, which is what the 87c hand run saw with an idle
//! Claude Code in a second tab. The first byte after the quiet stretch is drained on a turn (a
//! napped process still wakes for its pipes), and that turn begins the activity again.
//!
//! **Compare and record, once a turn** (`FolioApp::settle_the_put_away_activity`, after every
//! window's turn, beside the run's icon): begun on the turn it is first wanted, let go on the turn
//! it is no longer — the window brought back, the work ended, or the work quiet for [`QUIET`],
//! which the loop is woken for ([`ActivityStand::quiet_at`]) — and **let go for good** by
//! `App::finish`, after which no turn begins it again (the loop's last turns run after the exit was
//! asked, as the icon's do).

use std::time::{Duration, Instant};

/// **How long work may write nothing before the activity is let go** (part (b)). Not a measure of
/// any program: a gap of any length is safe to nap through, because nothing blocks while nothing
/// is written. The stretch only keeps a writer that pauses between lines from beginning and ending
/// the activity on every line.
pub(crate) const QUIET: Duration = Duration::from_secs(10);

/// **Whether the run wants the activity**: a window is put away, work runs, and a pane has written
/// within [`QUIET`] of `now` (`last_output`, the newest drain that took bytes).
#[must_use]
pub(crate) fn the_activity_is_wanted(
    a_window_is_put_away: bool,
    work: crate::running_work::RunningWork,
    last_output: Option<Instant>,
    now: Instant,
) -> bool {
    a_window_is_put_away
        && work.any()
        && last_output.is_some_and(|at| now.saturating_duration_since(at) < QUIET)
}

/// **The activity the run holds, if any, whether it has ended for good, and when a pane last
/// wrote.**
pub(crate) struct ActivityStand<A> {
    held: Option<A>,
    ended_for_good: bool,
    last_output: Option<Instant>,
}

impl<A> Default for ActivityStand<A> {
    fn default() -> Self {
        Self {
            held: None,
            ended_for_good: false,
            last_output: None,
        }
    }
}

impl<A> ActivityStand<A> {
    /// **A drain took bytes out of a pane at `at`** — every window's, put away or not: the
    /// newest is kept.
    pub(crate) fn heard_output(&mut self, at: Instant) {
        self.last_output = Some(self.last_output.map_or(at, |last| last.max(at)));
    }

    /// When a pane last wrote, as [`Self::heard_output`] kept it.
    pub(crate) const fn last_output(&self) -> Option<Instant> {
        self.last_output
    }

    /// **The instant the held activity is let go if nothing writes before it** — the loop's wake
    /// for it, so that the quiet stretch ends on a turn even when nothing else wakes the loop.
    /// `None` while nothing is held.
    pub(crate) fn quiet_at(&self) -> Option<Instant> {
        self.held.as_ref()?;
        self.last_output.map(|at| at + QUIET)
    }

    /// **This turn's answer, compared with the last one's**: `begin` is asked only on the turn
    /// the activity is first wanted, and the held one dropped (ended) on the turn it is not. A
    /// refused beginning is said through `note` and asked again on the next turn that wants it.
    pub(crate) fn answer_the_turn(
        &mut self,
        wanted: bool,
        begin: impl FnOnce() -> Result<A, String>,
        note: impl FnOnce(&str),
    ) {
        if !wanted || self.ended_for_good {
            self.held = None;
            return;
        }
        if self.held.is_some() {
            return;
        }
        match begin() {
            Ok(activity) => self.held = Some(activity),
            Err(error) => note(&format!("BT_PUT_AWAY the activity: {error}")),
        }
    }

    /// **Let it go, and begin none again** — `App::finish`, after the run's last write.
    pub(crate) fn let_go_for_good(&mut self) {
        self.held = None;
        self.ended_for_good = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::running_work::RunningWork;
    use std::cell::RefCell;
    use std::rc::Rc;

    /// An activity that says when it ends.
    struct EndSaid(Rc<RefCell<Vec<&'static str>>>);

    impl Drop for EndSaid {
        fn drop(&mut self) {
            self.0.borrow_mut().push("ended");
        }
    }

    const WORK: RunningWork = RunningWork {
        agents: 1,
        commands: 0,
    };

    /// RED (R7 of 2026-11-20) — **wanted only while a window is put away and work runs**: a
    /// put-away run with nothing running, and a shown run with work, want none.
    ///
    /// PLANT 87c-P55: drop the put-away term from `the_activity_is_wanted` — a shown run that
    /// works wants it.
    #[test]
    fn the_activity_is_wanted_only_while_put_away_with_work() {
        let now = Instant::now();
        let spoke = Some(now);
        assert!(the_activity_is_wanted(true, WORK, spoke, now));
        assert!(!the_activity_is_wanted(true, RunningWork::NONE, spoke, now));
        assert!(!the_activity_is_wanted(false, WORK, spoke, now));
        assert!(!the_activity_is_wanted(
            false,
            RunningWork::NONE,
            spoke,
            now
        ));
    }

    /// RED (0.4.11 plan row 15, part (b)) — **work that has written nothing for [`QUIET`] wants
    /// no activity**: measured with 0.4.10, one idle `sleep 900` in a put-away window held App
    /// Nap off for as long as it ran. Wanted while the last output is younger than the stretch,
    /// not at its end, and not when no pane has ever written.
    ///
    /// PLANT k15-P2: drop the last-output term from `the_activity_is_wanted` - quiet work wants it.
    #[test]
    fn work_that_has_written_nothing_for_the_quiet_stretch_wants_no_activity() {
        let spoke = Instant::now();
        let just_inside = spoke + QUIET - Duration::from_millis(1);
        assert!(the_activity_is_wanted(true, WORK, Some(spoke), just_inside));
        assert!(!the_activity_is_wanted(
            true,
            WORK,
            Some(spoke),
            spoke + QUIET
        ));
        assert!(!the_activity_is_wanted(
            true,
            WORK,
            Some(spoke),
            spoke + Duration::from_secs(180)
        ));
        assert!(!the_activity_is_wanted(true, WORK, None, spoke));
    }

    /// RED — **the stand keeps the newest output, and names the wake that ends the quiet
    /// stretch only while it holds the activity**: an older drain's instant does not move the
    /// stretch back, and a stand holding nothing books no wake.
    #[test]
    fn the_stand_books_the_end_of_the_quiet_stretch_only_while_it_holds() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let spoke = Instant::now();
        let mut stand = ActivityStand::default();
        assert_eq!(stand.quiet_at(), None);
        stand.heard_output(spoke + Duration::from_secs(2));
        stand.heard_output(spoke);
        assert_eq!(stand.last_output(), Some(spoke + Duration::from_secs(2)));
        assert_eq!(stand.quiet_at(), None, "nothing held, no wake");
        stand.answer_the_turn(
            true,
            || Ok(EndSaid(Rc::clone(&told))),
            |_| panic!("nothing refused"),
        );
        assert_eq!(
            stand.quiet_at(),
            Some(spoke + Duration::from_secs(2) + QUIET)
        );
        stand.answer_the_turn(
            false,
            || Ok(EndSaid(Rc::clone(&told))),
            |_| panic!("nothing refused"),
        );
        assert_eq!(*told.borrow(), ["ended"]);
        assert_eq!(stand.quiet_at(), None);
    }

    /// RED — **begun once while wanted, ended once when not, and never again after the end for
    /// good**; a refused beginning is said and asked again on the next turn.
    #[test]
    fn the_stand_begins_once_ends_once_and_stays_ended_for_good() {
        let told = Rc::new(RefCell::new(Vec::new()));
        let begin = |told: &Rc<RefCell<Vec<&'static str>>>| {
            told.borrow_mut().push("begun");
            Ok(EndSaid(Rc::clone(told)))
        };
        let mut stand = ActivityStand::default();
        stand.answer_the_turn(true, || begin(&told), |_| panic!("nothing refused"));
        stand.answer_the_turn(true, || begin(&told), |_| panic!("nothing refused"));
        assert!(stand.held.is_some());
        stand.answer_the_turn(false, || begin(&told), |_| panic!("nothing refused"));
        assert!(stand.held.is_none());
        assert_eq!(*told.borrow(), ["begun", "ended"]);
        let mut said = Vec::new();
        stand.answer_the_turn(
            true,
            || Err("refused".to_owned()),
            |line| said.push(line.to_owned()),
        );
        assert!(stand.held.is_none(), "a refusal holds nothing");
        assert_eq!(said, ["BT_PUT_AWAY the activity: refused"]);
        stand.answer_the_turn(true, || begin(&told), |_| panic!("nothing refused"));
        assert!(stand.held.is_some(), "and the next turn asks again");
        stand.let_go_for_good();
        stand.answer_the_turn(true, || begin(&told), |_| panic!("nothing refused"));
        assert!(
            stand.held.is_none(),
            "nothing begins after the end for good"
        );
        assert_eq!(*told.borrow(), ["begun", "ended", "begun", "ended"]);
    }
}
