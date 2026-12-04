//! **The semantic expiry rule: how long a standing credential may stand, and the clock that
//! says when each one runs out** (`docs/plans/design/ownership-census-2026-09-25.md` §5.1).
//!
//! It lived in `bt-app`'s `attention_wire` until `bt-workbench` was born, and the ledger
//! depended on the adapter for it. The rule belongs with the ledger (`docs/ARCHITECTURE.md` §12.1),
//! so the dependency now points the other way: `attention_wire` imports [`WaitClock`] from here.
//! Since A4 the clock is one child's, held beside its ledger in [`super::ChildAttention`], which
//! arms and forgets it as the events it applies say; *when* it is spent — `settle_attention` —
//! stays in `bt-app` with the turn it belongs to.

use std::time::{Duration, Instant};

use super::{ClearClass, ClearReason, ClearSelector, Event, WaitOwner, WaitSlot};

/// How long a strong credential may stand with nothing having ended it.
///
/// Ten minutes, which is upstream's own synchronous timeout for a permission request — the longest
/// a well-behaved producer's wait can legitimately last. This is hygiene and not correctness: the
/// ledger's watermark already guarantees that the next genuine request is seen whether or not this
/// ever fires (§11.4.3). What it prevents is a badge outliving the thing it reports, which is the
/// 2026-08-21 defect stated in general form.
pub const WAIT_TTL: Duration = Duration::from_secs(600);

/// **When each standing credential runs out**, and nothing else.
///
/// Beside the ledger rather than inside it, for the ledger's own stated reason: it is a pure
/// function of arrivals, the frame's facts are handed in, and a clock is one of those facts. This
/// holds no credential — only a deadline per owner and slot — so the two cannot disagree about
/// *whether* a pane is asking; the worst a drifted entry can do is produce a clear for something
/// that has already gone, which the ledger answers with no change and no line.
///
/// **Per owner** (C1; the note's §2.9): a deadline is its wait's owner's, a clear forgets only its
/// own owner's, and what comes due clears only the owner that armed it.
#[derive(Clone, Debug, Default)]
pub(crate) struct WaitClock {
    entries: Vec<(WaitOwner, WaitSlot, Instant)>,
}

impl WaitClock {
    /// Start (or restart) one owner's slot's ten minutes.
    pub(crate) fn arm(&mut self, owner: WaitOwner, slot: &WaitSlot, now: Instant) {
        let deadline = now + WAIT_TTL;
        match self
            .entries
            .iter_mut()
            .find(|(whose, held, _)| *whose == owner && held == slot)
        {
            Some(entry) => entry.2 = deadline,
            None => self.entries.push((owner, slot.clone(), deadline)),
        }
    }

    /// Forget whatever a clear of `owner`'s has just retired.
    pub(crate) fn forget(&mut self, owner: WaitOwner, selector: &ClearSelector) {
        self.entries
            .retain(|(whose, slot, _)| *whose != owner || !selector_takes(selector, slot));
    }

    /// Forget every deadline: the waits they stood for are all gone.
    pub(crate) fn forget_all(&mut self) {
        self.entries.clear();
    }

    /// The next instant this pane owes the loop a wake-up, or `None`.
    ///
    /// `None` for a pane with nothing standing, which is every pane almost always — so an idle
    /// window asks for no wake-ups at all on this account.
    #[must_use]
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.entries.iter().map(|(_, _, at)| *at).min()
    }

    /// The clears that have come due, each its own owner's, removing them as it goes.
    ///
    /// `Boundary`, because a timer is not a receipt: it is not evidence that anything ended, it is
    /// this build giving up on being told. Giving up has to be unconditional or it would leave
    /// exactly the entries it exists to sweep.
    pub(crate) fn due(&mut self, now: Instant) -> Vec<Event> {
        let mut expired = Vec::new();
        self.entries.retain(|(owner, slot, at)| {
            if *at > now {
                return true;
            }
            expired.push(Event::StrongClear {
                owner: *owner,
                selector: match slot {
                    WaitSlot::Keyed { kind, key } => ClearSelector::Key {
                        kind: *kind,
                        key: key.clone(),
                    },
                    WaitSlot::Level(kind) => ClearSelector::Kind(*kind),
                },
                class: ClearClass::Boundary,
                reason: ClearReason::Ttl,
                begins_turn: false,
            });
            false
        });
        expired
    }
}

/// Whether a clear aimed by `selector` takes `slot`.
fn selector_takes(selector: &ClearSelector, slot: &WaitSlot) -> bool {
    match selector {
        ClearSelector::All => true,
        ClearSelector::Kind(kind) => slot.kind() == *kind,
        ClearSelector::Key { kind, key } => {
            slot == &WaitSlot::Keyed {
                kind: *kind,
                key: key.clone(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attention::WaitKind;

    /// **The clock is hygiene and it expires as a boundary.**
    #[test]
    fn a_standing_credential_runs_out_after_ten_minutes_and_not_before() {
        let start = Instant::now();
        let mut clock = WaitClock::default();
        let slot = WaitSlot::Level(WaitKind::Permission);
        clock.arm(WaitOwner::Pane, &slot, start);
        assert_eq!(clock.deadline(), Some(start + WAIT_TTL));
        assert!(
            clock
                .due(start + WAIT_TTL - Duration::from_secs(1))
                .is_empty()
        );
        assert_eq!(
            clock.due(start + WAIT_TTL),
            [Event::StrongClear {
                owner: WaitOwner::Pane,
                selector: ClearSelector::Kind(WaitKind::Permission),
                class: ClearClass::Boundary,
                reason: ClearReason::Ttl,
                begins_turn: false,
            }],
            "a timer is not a receipt: it is this build giving up on being told, and giving up \
             conditionally would leave behind exactly the entry it exists to sweep"
        );
        assert_eq!(
            clock.deadline(),
            None,
            "a fired entry is gone, not repeated"
        );
    }

    /// Re-asserting a credential restarts its clock rather than adding a second one.
    #[test]
    fn a_restated_credential_keeps_one_deadline() {
        let start = Instant::now();
        let mut clock = WaitClock::default();
        let slot = WaitSlot::Level(WaitKind::Permission);
        clock.arm(WaitOwner::Pane, &slot, start);
        clock.arm(WaitOwner::Pane, &slot, start + Duration::from_secs(60));
        assert_eq!(
            clock.deadline(),
            Some(start + Duration::from_secs(60) + WAIT_TTL)
        );
        assert!(clock.due(start + WAIT_TTL).is_empty());
        clock.forget(WaitOwner::Pane, &ClearSelector::Kind(WaitKind::Permission));
        assert_eq!(clock.deadline(), None);
    }

    /// RED (A4; the note's §2.9) — **a deadline is its owner's**: the same slot armed by a run and
    /// by the pane is two deadlines, a clear forgets only its own owner's, and what comes due
    /// clears the owner that armed it.
    ///
    /// MUTATION: drop the owner from `forget`'s test and the pane's deadline goes with the run's.
    #[test]
    fn a_deadline_is_its_owners() {
        let start = Instant::now();
        let mut clock = WaitClock::default();
        let slot = WaitSlot::Level(WaitKind::Permission);
        let run = WaitOwner::Run(crate::session::agent::AgentEpoch::from_number(1));
        clock.arm(run, &slot, start);
        clock.arm(WaitOwner::Pane, &slot, start + Duration::from_secs(60));
        clock.forget(run, &ClearSelector::All);
        assert_eq!(
            clock.deadline(),
            Some(start + Duration::from_secs(60) + WAIT_TTL),
            "the run's clear took the run's deadline and left the pane's"
        );
        let due = clock.due(start + Duration::from_secs(60) + WAIT_TTL);
        assert!(
            matches!(
                due.as_slice(),
                [Event::StrongClear {
                    owner: WaitOwner::Pane,
                    ..
                }]
            ),
            "and the pane's, when it comes due, clears the pane's: {due:?}"
        );
    }

    /// An idle pane owes the loop nothing.
    #[test]
    fn a_pane_with_nothing_standing_asks_for_no_wake_ups() {
        assert_eq!(WaitClock::default().deadline(), None);
    }
}
