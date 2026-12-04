//! Every way a run ends reads as the outcome and cause it should.

use super::*;
use crate::tree::LeafFate;
use chrono::Utc;

fn merged(sha: &str) -> RunOutcome {
    RunOutcome::Merged {
        merged: sha.to_string(),
        note: "merged; build and test passed".to_string(),
        pr: None,
    }
}

fn failure(kind: FailureKind) -> Failure {
    Failure {
        tests: vec!["a::fails".to_string()],
        files: vec!["src/lib.rs".to_string()],
        ..Failure::new(kind, "it failed\nwith more")
    }
}

fn hold(kind: HoldKind) -> Hold {
    let now = Utc::now();
    Hold {
        reason: "the queue holds".to_string(),
        kind,
        since: now,
        retry_at: now,
        target_tip: None,
        tests: vec!["a::broken".to_string()],
        excerpt: None,
        suspects: Vec::new(),
    }
}

fn flaky() -> RunFacts {
    RunFacts {
        flaky: vec!["a::flaky".to_string()],
        ..RunFacts::default()
    }
}

fn failed(kind: FailureKind) -> RunOutcome {
    RunOutcome::Failed(failure(kind))
}

fn held_by(kind: HoldKind) -> RunOutcome {
    RunOutcome::Held(hold(kind))
}

#[test]
fn a_single_run_reads_as_its_outcome_and_whose_fault_it_was() {
    use FailureKind as F;
    use RunCause as C;
    use RunResult as R;
    let none = RunFacts::default;
    let cases = [
        (merged("m1"), none(), false, R::Landed, C::Clean),
        (merged("m1"), flaky(), false, R::Landed, C::Flaky),
        (failed(F::Conflict), none(), false, R::Failed, C::Conflict),
        (failed(F::Check), none(), false, R::Failed, C::Entry),
        (failed(F::Refused), none(), false, R::Failed, C::Forge),
        (failed(F::Cancelled), none(), false, R::Failed, C::Cancelled),
        (failed(F::Other), none(), false, R::Failed, C::Other),
        (failed(F::Other), none(), true, R::Failed, C::Timeout),
        (
            held_by(HoldKind::TargetBroken),
            none(),
            false,
            R::Held,
            C::TargetBroken,
        ),
        (
            held_by(HoldKind::ForgeUnavailable),
            none(),
            false,
            R::Held,
            C::Forge,
        ),
        (
            held_by(HoldKind::LeaseLost),
            none(),
            false,
            R::Held,
            C::Lease,
        ),
        (held_by(HoldKind::Runner), none(), false, R::Held, C::Runner),
    ];
    for (outcome, facts, timed_out, result, cause) in cases {
        let verdict = single(&outcome, &facts, timed_out);
        assert_eq!(
            (verdict.outcome, verdict.cause),
            (result, cause),
            "{outcome:?}"
        );
    }
}

#[test]
fn a_landing_names_its_commit_and_a_flaky_one_its_tests() {
    let verdict = single(&merged("m1"), &flaky(), false);
    assert_eq!(verdict.landed.as_deref(), Some("m1"));
    assert_eq!(verdict.landed_entries, 1);
    assert_eq!(verdict.tests, ["a::flaky"]);
    let failed = single(
        &RunOutcome::Failed(failure(FailureKind::Conflict)),
        &RunFacts::default(),
        false,
    );
    assert_eq!(failed.files, ["src/lib.rs"]);
    assert_eq!(failed.landed, None);
}

fn batch_failed(tried: usize) -> BatchOutcome {
    BatchOutcome::Failed {
        tried,
        failure: failure(FailureKind::Check),
    }
}

#[test]
fn a_batch_reads_as_landed_split_partly_held_or_requeued() {
    use RunCause as C;
    use RunResult as R;
    let partly = BatchOutcome::Partly {
        landed: vec![merged("m1")],
        tried: 2,
        failure: failure(FailureKind::Check),
    };
    let two = BatchOutcome::Landed(vec![merged("m1"), merged("m2")]);
    let broken = BatchOutcome::Held(hold(HoldKind::TargetBroken));
    let cases = [
        (two.clone(), false, R::Landed, C::Clean, 2),
        (
            BatchOutcome::Landed(Vec::new()),
            false,
            R::Requeued,
            C::Other,
            0,
        ),
        (partly, false, R::Partly, C::Batch, 1),
        (batch_failed(3), false, R::Split, C::Batch, 0),
        (broken, false, R::Held, C::TargetBroken, 0),
        (BatchOutcome::Single, false, R::Requeued, C::Other, 0),
        (BatchOutcome::Single, true, R::Requeued, C::Timeout, 0),
    ];
    for (outcome, timed_out, result, cause, landed) in cases {
        let verdict = batch(&outcome, timed_out);
        let got = (verdict.outcome, verdict.cause, verdict.landed_entries);
        assert_eq!(got, (result, cause, landed), "{outcome:?}");
    }
    assert_eq!(batch(&batch_failed(3), false).tests, ["a::fails"]);
    assert_eq!(batch(&two, false).landed.as_deref(), Some("m2"));
}

fn leaf(check: LeafCheck) -> LeafFate {
    LeafFate { joined: 2, check }
}

fn round_of(root: Vec<GroupFate>, leaves: Vec<LeafFate>) -> RoundOutcome {
    RoundOutcome {
        root,
        leaves,
        held: None,
    }
}

/// Each case's round reads as its outcome and cause.
fn assert_rounds(cases: Vec<(RoundOutcome, bool, RunResult, RunCause)>) {
    for (outcome, timed_out, result, cause) in cases {
        let verdict = round(&outcome, timed_out);
        let got = (verdict.outcome, verdict.cause);
        assert_eq!(got, (result, cause), "{outcome:?}");
    }
}

#[test]
fn a_tree_round_reads_from_its_root() {
    let landed = || GroupFate::Landed(vec![merged("m1")]);
    let root_failed = GroupFate::Failed(failure(FailureKind::Check));
    let one = round_of(vec![landed()], Vec::new());
    let partly = round_of(vec![landed(), root_failed], Vec::new());
    let conflicted = round_of(vec![GroupFate::Conflicted], Vec::new());
    assert_rounds(vec![
        (one, false, RunResult::Landed, RunCause::Clean),
        (partly, false, RunResult::Partly, RunCause::Batch),
        (conflicted, false, RunResult::Split, RunCause::Batch),
    ]);
}

#[test]
fn a_tree_round_reads_from_its_leaves_its_hold_and_its_time() {
    let leaf_failed = round_of(
        Vec::new(),
        vec![leaf(LeafCheck::Failed(failure(FailureKind::Check)))],
    );
    let leaf_passed = round_of(Vec::new(), vec![leaf(LeafCheck::Passed)]);
    let too_long = round_of(vec![GroupFate::Waits], Vec::new());
    let held = RoundOutcome {
        held: Some(hold(HoldKind::ForgeUnavailable)),
        ..round_of(Vec::new(), Vec::new())
    };
    assert_rounds(vec![
        (leaf_failed, false, RunResult::Split, RunCause::Batch),
        (leaf_passed, false, RunResult::Requeued, RunCause::Clean),
        (too_long, true, RunResult::Requeued, RunCause::Timeout),
        (held, false, RunResult::Held, RunCause::Forge),
    ]);
}

#[test]
fn a_tree_round_counts_each_level_apart() {
    let outcome = round_of(
        vec![
            GroupFate::Landed(vec![merged("m1")]),
            GroupFate::Failed(failure(FailureKind::Check)),
            GroupFate::Conflicted,
            GroupFate::Waits,
            GroupFate::Waits,
        ],
        vec![
            leaf(LeafCheck::Passed),
            leaf(LeafCheck::Passed),
            leaf(LeafCheck::Failed(failure(FailureKind::Check))),
            leaf(LeafCheck::Untested),
        ],
    );
    let tally = round(&outcome, false).tally.expect("a round has a tally");
    assert_eq!(
        tally,
        crate::runs::RoundTally {
            root_landed: 1,
            root_failed: 1,
            root_conflicted: 1,
            root_waiting: 2,
            leaves_passed: 2,
            leaves_failed: 1,
            leaves_untested: 1,
        }
    );
    let held = RoundOutcome {
        held: Some(hold(HoldKind::Runner)),
        ..outcome
    };
    assert!(
        round(&held, false).tally.is_some(),
        "a held round counts too"
    );
    assert!(batch(&BatchOutcome::Single, false).tally.is_none());
}

#[test]
fn a_run_cut_off_is_interrupted_for_its_cause() {
    for cause in [
        RunCause::Restart,
        RunCause::Stall,
        RunCause::Runner,
        RunCause::Other,
    ] {
        let verdict = interrupted(cause, "cut off");
        assert_eq!(
            (verdict.outcome, verdict.cause),
            (RunResult::Interrupted, cause)
        );
        assert_eq!(verdict.reason, "cut off");
    }
}
