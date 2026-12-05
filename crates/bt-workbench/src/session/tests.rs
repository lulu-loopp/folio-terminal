//! The registry's pure tests: the note's §5 acceptance cases that fall in A3a, each saying what is
//! refused as well as what passes (`docs/plans/design/session-identity-2026-12-03.md` §5).

use super::*;

/// A line the routing parked, told apart by its number.
type Line = u32;
fn registry() -> Registry<Line> {
    Registry::new(Boot::from_bits(0xb007))
}

/// A verifier told apart by `n` (the adapter's digest stands in for it here).
fn verifier(n: u128) -> ToolVerifier {
    let mut digest = [0; 32];
    digest[..16].copy_from_slice(&n.to_le_bytes());
    ToolVerifier::from_digest(digest)
}

/// Fresh bits for the `n`th child of a test: attention and tool drawn from disjoint ranges.
fn fresh(n: u128) -> FreshCredentials {
    FreshCredentials {
        attention: 0xa000 + n,
        tool: Some(verifier(0x7000 + n)),
    }
}

fn attention(n: u128) -> AttentionCap {
    AttentionCap(0xa000 + n)
}

fn tool(n: u128) -> ToolVerifier {
    verifier(0x7000 + n)
}

/// A session with its first child committed and running.
fn running(registry: &mut Registry<Line>, id: u128) -> SessionId {
    let session = registry.create(id).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(id * 100 + 1),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed");
    session
}

fn number(n: u32) -> Incarnation {
    Incarnation(NonZeroU32::new(n).expect("non-zero"))
}

/// **I2** — a replacement invalidates capabilities: once a successor commits, its predecessor's
/// attention capability and tool credential name nothing, and the successor's name it.
#[test]
fn a_committed_child_refuses_the_previous_credentials() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    assert_eq!(
        registry
            .by_attention(attention(101))
            .map(|found| found.phase),
        Some(ChildPhase::Current)
    );
    let successor = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(102),
            ChildProgram::Shell,
            None,
        )
        .expect("a restart reserves");
    assert_eq!(successor.incarnation(), number(2));
    // While the successor is reserved the predecessor still answers.
    assert!(registry.by_attention(attention(101)).is_some());
    let commit = registry
        .commit_child(successor, ChildLanding::Running)
        .expect("committed");
    assert_eq!(commit.superseded, Some(number(1)));
    assert_eq!(
        registry.by_attention(attention(101)),
        None,
        "the predecessor's capability"
    );
    assert_eq!(
        registry.by_tool(tool(101)),
        None,
        "the predecessor's tool credential"
    );
    assert_eq!(
        registry.by_attention(attention(102)),
        Some(Resolved {
            session,
            incarnation: number(2),
            phase: ChildPhase::Current,
        })
    );
}

/// **Case 1** — reservation failure and retry: a refused spawn aborts, its number stays burnt
/// and its capability is unmapped; the next restart reserves the next number and commits.
#[test]
fn a_refused_spawn_burns_its_number_and_the_retry_commits_the_next() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    let refused = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(102),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    // One reservation at a time: a second restart is refused while the first stands.
    assert_eq!(
        registry.reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(103),
            ChildProgram::Shell,
            None
        ),
        Err(ReserveRefusal::Held)
    );
    let aborted = registry.abort_child(refused).expect("aborted");
    assert_eq!(aborted.incarnation, number(2));
    assert_eq!(registry.by_attention(attention(102)), None, "unmapped");
    assert!(
        registry.by_attention(attention(101)).is_some(),
        "the shell it would have replaced"
    );
    let retry = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(104),
            ChildProgram::Shell,
            None,
        )
        .expect("a retry reserves");
    assert_eq!(retry.incarnation(), number(3), "number 2 is burnt");
    let commit = registry
        .commit_child(retry, ChildLanding::Running)
        .expect("committed");
    assert_eq!(commit.incarnation, number(3));
    assert_eq!(commit.superseded, Some(number(1)));
}

/// **A token is good for its own child only**: the token of a birth that was given up, presented
/// while a later birth of the same session is reserved, neither commits nor aborts that later
/// one, whose capability still names it as reserved and whose own token still lands it.
///
/// MUTATION (plant-05-05-P3): let `commit_child` take whatever reservation stands, and the stale
/// token lands the later child.
#[test]
fn an_earlier_token_neither_commits_nor_aborts_a_later_reservation() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    let refused = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(102),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    registry.abort_child(refused).expect("aborted");
    let retry = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(103),
            ChildProgram::Shell,
            None,
        )
        .expect("a retry reserves");
    let stale = || Reservation {
        session,
        incarnation: number(2),
        purpose: ChildPurpose::Spawn,
    };
    assert_eq!(
        registry.commit_child(stale(), ChildLanding::Running),
        Err(StaleToken {
            session,
            incarnation: number(2),
        })
    );
    assert!(registry.abort_child(stale()).is_err());
    assert_eq!(
        registry
            .by_attention(attention(103))
            .map(|found| (found.incarnation, found.phase)),
        Some((number(3), ChildPhase::Reserved)),
        "the later child is still being born"
    );
    assert_eq!(
        registry
            .by_attention(attention(101))
            .map(|found| found.phase),
        Some(ChildPhase::Current),
        "and the running child is untouched"
    );
    let commit = registry
        .commit_child(retry, ChildLanding::Running)
        .expect("its own token lands it");
    assert_eq!(commit.incarnation, number(3));
}

/// **Case 2, the registry's half** — a session ended while its child is being born aborts the
/// reservation: the late landing's token is stale, nothing is installed, and the child's
/// capability names nothing.
#[test]
fn a_landing_after_its_session_ended_is_stale_and_installs_nothing() {
    let mut registry = registry();
    let session = registry.create(1).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(1),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    assert!(registry.end(session));
    assert_eq!(registry.by_attention(attention(1)), None);
    assert_eq!(
        registry.commit_child(token, ChildLanding::Running),
        Err(StaleToken {
            session,
            incarnation: number(1),
        })
    );
    assert_eq!(registry.by_attention(attention(1)), None);
    assert_eq!(
        registry.reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(2),
            ChildProgram::Shell,
            None
        ),
        Err(ReserveRefusal::Ended),
        "a tombstone has no children"
    );
}

/// **A token is spent once**: a second landing of one birth — presented as a token naming the
/// child that is already current — is stale and changes nothing.
///
/// MUTATION (plant-05-05-P1): let `commit_child` answer a token naming the current child as a
/// landing, and the child is committed twice.
#[test]
fn a_token_naming_the_current_child_is_stale() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    let again = Reservation {
        session,
        incarnation: number(1),
        purpose: ChildPurpose::Spawn,
    };
    assert_eq!(
        registry.commit_child(again, ChildLanding::Running),
        Err(StaleToken {
            session,
            incarnation: number(1),
        })
    );
    let again = Reservation {
        session,
        incarnation: number(1),
        purpose: ChildPurpose::Spawn,
    };
    assert!(registry.abort_child(again).is_err());
    assert_eq!(
        registry
            .by_attention(attention(101))
            .map(|found| found.phase),
        Some(ChildPhase::Current),
        "the running child is untouched"
    );
}

/// **Case 3** — exit before commit: a successor that is dead at its landing commits as ended, its
/// capability refused from the commit on; what it parked is dropped and counted, never handed
/// back (so a parked `SessionStart` opens nothing), and it supersedes its predecessor all the same.
///
/// MUTATION (plant-05-05-P9): hand a dead child's parked lines back at its commit — the replay is
/// not empty.
#[test]
fn a_child_dead_at_its_landing_commits_ended_and_answers_nothing() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(102),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    assert_eq!(
        registry.park(session, number(2), 7),
        ParkAnswer::Held,
        "a line before the landing"
    );
    let commit = registry
        .commit_child(
            token,
            ChildLanding::Exited {
                cause: ExitCause::Own,
            },
        )
        .expect("committed");
    assert!(commit.ended);
    assert_eq!(
        commit.replay,
        Vec::<u32>::new(),
        "a dead child's lines are not replayed"
    );
    assert_eq!(commit.dropped, 1, "they are counted");
    assert_eq!(commit.superseded, Some(number(1)));
    assert_eq!(
        registry.by_attention(attention(102)),
        None,
        "refused from the commit"
    );
    assert_eq!(registry.by_attention(attention(101)), None, "superseded");
    assert_eq!(
        registry.park(session, number(2), 8),
        ParkAnswer::NotReserved,
        "nothing parks for a landed child"
    );
}

/// **Case 4** — late predecessor exit: after a commit the old child's exit is stale, and the new
/// child stays current with its capability answering.
///
/// MUTATION (plant-05-05-P2): let `child_exited` take the session's current child whatever its
/// number, and the superseded child's late exit ends its successor.
#[test]
fn a_late_exit_of_the_superseded_child_is_stale_and_the_new_child_stays_current() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(102),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed");
    assert_eq!(
        registry.child_exited(session, number(1), ExitCause::Own),
        ExitAnswer::Stale
    );
    assert_eq!(registry.take_effect(session, number(1)), None);
    assert_eq!(
        registry
            .by_attention(attention(102))
            .map(|found| found.phase),
        Some(ChildPhase::Current)
    );
}

/// **Case 5** — predecessor exit while a successor is pending: the old child exits (its effect is
/// left once), the reservation stands, and it commits later.
#[test]
fn the_predecessor_may_exit_while_its_successor_is_reserved() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(102),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    assert_eq!(
        registry.child_exited(session, number(1), ExitCause::Own),
        ExitAnswer::Exited
    );
    assert_eq!(registry.by_attention(attention(101)), None);
    assert_eq!(
        registry
            .by_attention(attention(102))
            .map(|found| found.phase),
        Some(ChildPhase::Reserved),
        "the reservation stands"
    );
    assert_eq!(
        registry.take_effect(session, number(1)),
        Some(ChildEnd::Unchanged)
    );
    let commit = registry
        .commit_child(token, ChildLanding::Running)
        .expect("the reservation commits later");
    assert_eq!(commit.superseded, Some(number(1)));
}

/// **Effects are consumed once**: an exit computes its effect once; a second report of it is
/// `AlreadyExited` and computes nothing — not even the system's end, which would keep what the
/// first end consumed; the effect is taken once.
#[test]
fn an_exit_leaves_its_effect_for_exactly_one_take() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    assert_eq!(
        registry.child_exited(session, number(1), ExitCause::Own),
        ExitAnswer::Exited
    );
    assert_eq!(
        registry.child_exited(session, number(1), ExitCause::System),
        ExitAnswer::AlreadyExited
    );
    assert_eq!(
        registry.take_effect(session, number(1)),
        Some(ChildEnd::Unchanged)
    );
    assert_eq!(
        registry.take_effect(session, number(1)),
        None,
        "a second pass"
    );
}

/// **Case 26** — a resumed child dead before its landing: the commit leaves the effect; the
/// reaper's report is `AlreadyExited`; the effect is taken once.
#[test]
fn a_child_dead_at_its_landing_leaves_its_effect_for_exactly_one_take() {
    let mut registry = registry();
    let session = registry.create(1).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(1),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    registry
        .commit_child(
            token,
            ChildLanding::Exited {
                cause: ExitCause::Own,
            },
        )
        .expect("committed");
    assert_eq!(
        registry.child_exited(session, number(1), ExitCause::Own),
        ExitAnswer::AlreadyExited
    );
    assert_eq!(
        registry.take_effect(session, number(1)),
        Some(ChildEnd::Unchanged)
    );
    assert_eq!(registry.take_effect(session, number(1)), None);
}

/// **Case 23, the registry's half** — a birth that produced no child commits `NotStarted`: no
/// capability answers, and its effect waits for one take; the hand-back's reservation then
/// supersedes it.
#[test]
fn a_birth_with_no_child_commits_not_started_and_leaves_its_effect_once() {
    let mut registry = registry();
    let session = registry.create(1).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(1),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    let commit = registry
        .commit_child(token, ChildLanding::NotStarted)
        .expect("committed");
    assert!(commit.ended);
    assert_eq!(registry.by_attention(attention(1)), None);
    assert_eq!(
        registry.take_effect(session, number(1)),
        Some(ChildEnd::Unchanged),
        "a shell with no resume asks nothing; the agent module's case 23 is the hand-back"
    );
    let hand_back = registry
        .reserve_child(
            session,
            ChildPurpose::HandBack,
            fresh(2),
            ChildProgram::Shell,
            None,
        )
        .expect("the hand-back reserves");
    assert_eq!(hand_back.purpose(), ChildPurpose::HandBack);
    // A refused hand-back finds the effect already taken: nothing asks again.
    registry.abort_child(hand_back).expect("aborted");
    assert_eq!(registry.take_effect(session, number(1)), None);
}

/// **Parked lines**: a reserved child's lines wait for its commit, in order, bounded with the
/// oldest dropped and counted; an abort drops them.
#[test]
fn lines_for_a_reserved_child_are_replayed_at_its_commit_and_dropped_at_its_abort() {
    let mut registry = registry();
    let session = registry.create(1).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(1),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    let bound = u32::try_from(PARKED_BOUND).expect("small");
    for line in 0..bound {
        assert_eq!(registry.park(session, number(1), line), ParkAnswer::Held);
    }
    assert_eq!(
        registry.park(session, number(1), bound),
        ParkAnswer::HeldDroppingOldest
    );
    let commit = registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed");
    assert_eq!(commit.dropped, 1);
    assert_eq!(commit.replay.first(), Some(&1), "the oldest went");
    assert_eq!(commit.replay.last(), Some(&bound));
    assert_eq!(commit.replay.len(), PARKED_BOUND);

    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(2),
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    assert_eq!(registry.park(session, number(2), 9), ParkAnswer::Held);
    assert_eq!(
        registry.abort_child(token).map(|abort| abort.dropped),
        Ok(1)
    );
    assert_eq!(
        registry.park(session, number(2), 9),
        ParkAnswer::NotReserved
    );
}

/// **Case 13, the registry's half** — exhaustion: a session whose children reached `u32::MAX`
/// refuses another, and the child it has is untouched.
#[test]
fn a_session_at_the_last_number_refuses_a_child() {
    let mut registry = registry();
    let session = running(&mut registry, 1);
    registry.live.get_mut(&session).expect("live").last = u32::MAX;
    assert_eq!(
        registry.reserve_child(
            session,
            ChildPurpose::Spawn,
            fresh(102),
            ChildProgram::Shell,
            None
        ),
        Err(ReserveRefusal::Exhausted)
    );
    assert_eq!(
        registry.by_attention(attention(102)),
        None,
        "nothing minted"
    );
    assert!(registry.by_attention(attention(101)).is_some());
}

/// **Case 14** — credential types: the tool lookup takes only a verifier, so an attention
/// capability's bits digested as a tool credential resolve to nothing, and a tool credential's bits
/// presented to the attention lookup resolve to nothing, even when the bits are the same.
#[test]
fn an_attention_capability_is_no_tool_credential_and_the_reverse() {
    let mut registry = registry();
    let session = registry.create(1).expect("fresh");
    let token = registry
        .reserve_child(
            session,
            ChildPurpose::Spawn,
            FreshCredentials {
                attention: 0x51,
                tool: Some(verifier(0x52)),
            },
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed");
    assert!(registry.by_attention(AttentionCap(0x51)).is_some());
    assert!(registry.by_tool(verifier(0x52)).is_some());
    assert_eq!(
        registry.by_tool(verifier(0x51)),
        None,
        "the attention bits as a tool credential"
    );
    assert_eq!(
        registry.by_attention(AttentionCap(0x52)),
        None,
        "the tool bits as an attention capability"
    );
    // And a child reserved with no tool credential has none to find.
    let other = registry.create(2).expect("fresh");
    let token = registry
        .reserve_child(
            other,
            ChildPurpose::Spawn,
            FreshCredentials {
                attention: 0x61,
                tool: None,
            },
            ChildProgram::Shell,
            None,
        )
        .expect("reserved");
    registry
        .commit_child(token, ChildLanding::Running)
        .expect("committed");
    assert_eq!(registry.by_tool(verifier(0x61)), None);
}

/// **Case 11, the registry's half** — same-boot restore: an id never issued in this boot is kept;
/// one that is live, or that ended earlier in this boot, is reminted under fresh bits; fresh bits
/// that were issued too are refused.
#[test]
fn a_restored_id_already_issued_in_this_boot_is_reminted() {
    let mut registry = registry();
    let persisted = SessionId::parse("0000000000000000000000000000abcd").expect("hex");
    assert_eq!(
        registry.restore(persisted, 1),
        Ok(Readmission::Kept(persisted))
    );
    // The same document restored twice: a live collision.
    assert_eq!(
        registry.restore(persisted, 2),
        Ok(Readmission::Reminted {
            from: persisted,
            to: SessionId(2),
        })
    );
    // A window reopened from the session file after its pane closed: a tombstone.
    assert!(registry.end(persisted));
    assert!(!registry.is_live(persisted));
    assert_eq!(
        registry.restore(persisted, 3),
        Ok(Readmission::Reminted {
            from: persisted,
            to: SessionId(3),
        })
    );
    assert_eq!(registry.restore(persisted, 3), Err(IdIssued), "no retry");
    assert_eq!(registry.create(2), Err(IdIssued), "never reissued");
}

/// The wire's spelling: thirty-two lowercase hex digits and nothing else.
#[test]
fn a_credential_is_read_only_in_its_own_spelling() {
    let cap = AttentionCap(0x0123_4567_89ab_cdef_0123_4567_89ab_cdef);
    assert_eq!(cap.to_string(), "0123456789abcdef0123456789abcdef");
    assert_eq!(AttentionCap::parse(&cap.to_string()), Some(cap));
    assert_eq!(
        AttentionCap::parse("0123456789ABCDEF0123456789ABCDEF"),
        None
    );
    assert_eq!(AttentionCap::parse("123456789abcdef0123456789abcdef"), None);
    assert_eq!(
        AttentionCap::parse("+123456789abcdef0123456789abcdef"),
        None
    );
    assert_eq!(AttentionCap::parse(""), None);
    assert_eq!(
        SessionId::parse("00000000000000000000000000000001"),
        Some(SessionId(1))
    );
}

/// **The verifier comparison reads every byte** (the T-05-17 review, item 4; structural, not
/// timing): the fold behind [`ToolVerifier::matches`] consumes all 32 pairs whether the digests
/// differ at the first byte, the last, or nowhere, and answers a difference wherever it is.
#[test]
fn a_verifier_comparison_reads_every_byte_whatever_the_first_difference() {
    let held = [0x5a_u8; 32];
    for differs_at in [Some(0), Some(15), Some(31), None] {
        let mut presented = held;
        if let Some(at) = differs_at {
            presented[at] ^= 0x01;
        }
        let mut read = 0;
        let difference =
            digest_difference(held.iter().zip(presented.iter()).inspect(|_| read += 1));
        assert_eq!(read, 32, "{differs_at:?}");
        assert_eq!(difference == 0, differs_at.is_none(), "{differs_at:?}");
        assert_eq!(
            ToolVerifier::from_digest(held).matches(&ToolVerifier::from_digest(presented)),
            differs_at.is_none()
        );
    }
}

/// **Two verifiers that share the index are both found, each only by itself**: the index is the
/// digest's first eight bytes, and the whole digest decides. Removing one leaves the other.
#[test]
fn verifiers_that_share_an_index_are_told_apart_by_the_whole_digest() {
    let mut registry = registry();
    let first = registry.create(1).expect("fresh");
    let second = registry.create(2).expect("fresh");
    let mut digest = [7_u8; 32];
    let one = ToolVerifier::from_digest(digest);
    digest[31] = 8;
    let other = ToolVerifier::from_digest(digest);
    digest[0] = 9;
    let stranger = ToolVerifier::from_digest(digest);
    assert_eq!(one.index(), other.index());
    for (session, verifier, attention) in [(first, one, 0xb001), (second, other, 0xb002)] {
        let token = registry
            .reserve_child(
                session,
                ChildPurpose::Spawn,
                FreshCredentials {
                    attention,
                    tool: Some(verifier),
                },
                ChildProgram::Shell,
                None,
            )
            .expect("reserved");
        registry
            .commit_child(token, ChildLanding::Running)
            .expect("committed");
    }
    assert_eq!(
        registry.by_tool(one).map(|found| found.session),
        Some(first)
    );
    assert_eq!(
        registry.by_tool(other).map(|found| found.session),
        Some(second)
    );
    assert_eq!(registry.by_tool(stranger), None);
    assert!(registry.end(first));
    assert_eq!(
        registry.by_tool(one),
        None,
        "the ended session's verifier names nothing"
    );
    assert_eq!(
        registry.by_tool(other).map(|found| found.session),
        Some(second)
    );
}
