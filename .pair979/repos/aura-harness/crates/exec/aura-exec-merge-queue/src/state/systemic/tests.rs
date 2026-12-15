use super::*;
use crate::entry::{MergeRequest, Origin, QueuedPush};

fn at(minutes: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_700_000_000 + minutes * 60, 0).unwrap_or_default()
}

fn request(branch: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: format!("head-of-{branch}"),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

/// The failure of GitHub's check `name` on PR `number` at `head`.
fn github_check(name: &str, number: u64, head: &str) -> Failure {
    Failure::new(
        FailureKind::Check,
        format!("GitHub check {name} failed on PR #{number} at {head}"),
    )
}

/// Queue `branch`, run it and end it in `stage` with `failure` at
/// minute `when`. Returns the entry as it ended.
fn fail(
    state: &mut QueueState,
    branch: &str,
    stage: Stage,
    failure: Failure,
    when: i64,
) -> MergeEntry {
    let id = state.enqueue(request(branch), at(when)).id().clone();
    let running = state.claim_next(at(when)).unwrap();
    assert_eq!(running.id, id, "{branch} runs next");
    let mark = StageMark {
        stage,
        started_at: at(when),
        ended_at: Some(at(when)),
        passed: Some(false),
    };
    state.set_stages(&id, vec![mark]);
    state
        .finish(&id, RunOutcome::Failed(failure), at(when))
        .unwrap()
}

fn land(state: &mut QueueState, branch: &str, when: i64) {
    let id = state.enqueue(request(branch), at(when)).id().clone();
    state.claim_next(at(when)).unwrap();
    let merged = RunOutcome::Merged {
        merged: format!("tip-{when}"),
        note: "ok".to_string(),
        pr: None,
    };
    state.finish(&id, merged, at(when)).unwrap();
}

fn status_of(state: &QueueState, id: &EntryId) -> MergeStatus {
    state
        .entries
        .iter()
        .find(|entry| &entry.id == id)
        .map(|entry| entry.status)
        .unwrap()
}

#[test]
fn three_branches_failing_the_same_github_check_in_a_row_hold_the_queue_on_it() {
    let mut state = QueueState::default();
    let machete = |n, head| github_check("cargo machete", n, head);
    let first = fail(&mut state, "a", Stage::Land, machete(883, "1111aaaa"), 0);
    let second = fail(&mut state, "b", Stage::Land, machete(884, "2222bbbb"), 1);
    assert_eq!(first.status, MergeStatus::Failed, "two may be their own");
    assert_eq!(second.status, MergeStatus::Failed);
    assert!(state.hold.is_none());
    let third = fail(&mut state, "c", Stage::Land, machete(889, "3333cccc"), 2);
    assert_eq!(third.status, MergeStatus::Queued, "the third is held");
    assert_eq!(third.attempts, 0, "uncharged");
    let hold = state.hold.clone().unwrap();
    assert_eq!(hold.kind, HoldKind::Systemic);
    assert!(
        hold.reason.contains("GitHub check cargo machete failed"),
        "{}",
        hold.reason
    );
    assert!(
        hold.reason.contains("3 branches in a row (a, b, c)"),
        "{}",
        hold.reason
    );
    assert!(hold.reason.contains("land step"), "{}", hold.reason);
    for id in [&first.id, &second.id] {
        assert_eq!(status_of(&state, id), MergeStatus::Queued, "{id} goes back");
    }
    let (_, waiting) = state.systemic_hold().unwrap();
    assert_eq!(waiting.len(), 3, "all three wait on it");
    assert!(waiting
        .iter()
        .all(|entry| entry.attempts == 0 && entry.failure.is_none()));
    assert_eq!(
        state.claim_next(at(3)),
        None,
        "nothing starts while it holds"
    );
}

#[test]
fn different_checks_or_steps_never_make_one_streak() {
    let mut state = QueueState::default();
    let checks = [
        ("a", Stage::Land, "cargo machete"),
        ("b", Stage::Land, "cargo deny"),
        ("c", Stage::Land, "cargo audit"),
        ("d", Stage::Build, "cargo audit"),
        ("e", Stage::Land, "cargo audit"),
    ];
    for (when, (branch, stage, check)) in (0..).zip(checks) {
        fail(
            &mut state,
            branch,
            stage,
            github_check(check, 1, "1111aaaa"),
            when,
        );
    }
    assert!(state.hold.is_none(), "three checks, and another step");
    assert_eq!(state.streak.as_ref().unwrap().branches, ["e"]);
}

#[test]
fn the_same_command_failing_with_different_output_never_makes_one_streak() {
    let mut state = QueueState::default();
    let build = |output: &str| Failure {
        excerpt: Some(output.to_string()),
        ..Failure::new(
            FailureKind::Check,
            "build `cargo build` ended with exit 101",
        )
    };
    let errors = [
        ("f", "error[E0425]: cannot find value `x`"),
        ("g", "error[E0308]: mismatched types"),
        ("h", "error[E0425]: cannot find value `x`"),
    ];
    for (when, (branch, error)) in (0..).zip(errors) {
        fail(&mut state, branch, Stage::Build, build(error), when);
    }
    assert!(state.hold.is_none(), "each its own error");
    assert_eq!(state.streak.as_ref().unwrap().branches, ["h"]);
}

#[test]
fn a_landing_between_them_ends_the_streak() {
    let mut state = QueueState::default();
    let stalled = |n| Failure::new(FailureKind::Other, format!("took longer than {n} minutes"));
    fail(&mut state, "a", Stage::Test, stalled(180), 0);
    fail(&mut state, "b", Stage::Test, stalled(180), 1);
    land(&mut state, "c", 2);
    assert_eq!(state.streak, None);
    fail(&mut state, "d", Stage::Test, stalled(180), 3);
    assert!(state.hold.is_none(), "a and b came before the landing");
}

#[test]
fn an_ending_no_streak_takes_ends_it() {
    let mut state = QueueState::default();
    let check = || github_check("CI", 1, "1111aaaa");
    fail(&mut state, "a", Stage::Land, check(), 0);
    fail(&mut state, "b", Stage::Land, check(), 1);
    let conflict = Failure::new(FailureKind::Conflict, "conflicts with main in src/a.rs");
    fail(&mut state, "x", Stage::Merge, conflict, 2);
    assert_eq!(state.streak, None, "a conflict is its branch's own");
    fail(&mut state, "c", Stage::Land, check(), 3);
    assert!(state.hold.is_none());
}

#[test]
fn one_branch_failing_again_and_again_is_not_systemic() {
    let mut state = QueueState::default();
    for (n, when) in [(1, 0), (2, 10), (3, 60)] {
        let mut request = request("a");
        request.push.head = format!("h{n}");
        let id = state.enqueue(request, at(when)).id().clone();
        state.claim_next(at(when)).unwrap();
        let mark = StageMark {
            stage: Stage::Land,
            started_at: at(when),
            ended_at: Some(at(when)),
            passed: Some(false),
        };
        state.set_stages(&id, vec![mark]);
        let failure = RunOutcome::Failed(github_check("CI", 1, "1111aaaa"));
        assert_eq!(
            state.finish(&id, failure, at(when)).unwrap().status,
            MergeStatus::Failed
        );
    }
    assert!(state.hold.is_none(), "the throttle slows one branch down");
}

#[test]
fn a_branch_that_pushed_again_keeps_its_failure_and_waits_with_the_new_push() {
    let mut state = QueueState::default();
    let check = || github_check("CI", 1, "1111aaaa");
    let first = fail(&mut state, "a", Stage::Land, check(), 0);
    let mut fixed = request("a");
    fixed.push.head = "a-fixed".to_string();
    state.enqueue(fixed, at(1));
    let running = state.claim_next(at(1)).unwrap();
    assert_eq!(running.head, "a-fixed");
    let mark = StageMark {
        stage: Stage::Land,
        started_at: at(1),
        ended_at: Some(at(1)),
        passed: Some(false),
    };
    state.set_stages(&running.id, vec![mark]);
    state.finish(&running.id, RunOutcome::Failed(check()), at(1));
    fail(&mut state, "b", Stage::Land, check(), 2);
    let third = fail(&mut state, "c", Stage::Land, check(), 3);
    assert_eq!(third.status, MergeStatus::Queued);
    assert_eq!(
        status_of(&state, &running.id),
        MergeStatus::Queued,
        "a's newest goes back"
    );
    assert_eq!(
        status_of(&state, &first.id),
        MergeStatus::Failed,
        "a has one waiting entry: its newest push"
    );
}

#[test]
fn the_hold_ends_when_the_target_moves() {
    let mut state = QueueState::default();
    for (branch, when) in [("a", 0), ("b", 1), ("c", 2)] {
        fail(
            &mut state,
            branch,
            Stage::Land,
            github_check("CI", 1, "1111aaaa"),
            when,
        );
    }
    assert!(state.waits_on_target(), "it waits to learn the tip");
    assert!(
        state.release_hold("tip1", at(4)),
        "it takes the tip it is at"
    );
    assert_eq!(
        state.hold.as_ref().unwrap().target_tip.as_deref(),
        Some("tip1")
    );
    assert!(!state.release_hold("tip1", at(5)));
    assert!(state.release_hold("tip2", at(6)), "the target moved");
    assert_eq!(state.hold, None);
    assert!(
        state.claim_next(at(6)).is_some(),
        "the held entries run again"
    );
}

#[test]
fn after_its_retry_time_the_next_entry_failing_so_holds_again_uncharged() {
    let mut state = QueueState::default();
    let check = || github_check("CI", 1, "1111aaaa");
    for (branch, when) in [("a", 0), ("b", 1), ("c", 2)] {
        fail(&mut state, branch, Stage::Land, check(), when);
    }
    let since = state.hold.as_ref().unwrap().since;
    let later = (SYSTEMIC_RETRY + Duration::minutes(5)).num_minutes();
    assert_eq!(state.claim_next(at(10)), None);
    let retried = state.claim_next(at(later)).unwrap();
    assert_eq!(state.hold, None, "its time came");
    let mark = StageMark {
        stage: Stage::Land,
        started_at: at(later),
        ended_at: Some(at(later)),
        passed: Some(false),
    };
    state.set_stages(&retried.id, vec![mark]);
    let again = state
        .finish(&retried.id, RunOutcome::Failed(check()), at(later))
        .unwrap();
    assert_eq!(again.status, MergeStatus::Queued, "held at once");
    assert_eq!(again.attempts, 0);
    let hold = state.hold.as_ref().unwrap();
    assert_eq!(hold.since, since, "the same hold");
    assert_eq!(hold.retry_at, at(later) + SYSTEMIC_RETRY);
}

#[test]
fn stalls_of_three_branches_in_the_same_step_hold_the_queue() {
    let mut state = QueueState::default();
    let why = "a step stalled past its limit; the run was cut off";
    // The first two were cut off as often as they may be and failed; the
    // third went back to wait, charged, until the hold.
    for (branch, when, max_attempts) in [("zpay-a", 0, 1), ("zpay-b", 40, 1), ("zpay-c", 80, 3)] {
        state.enqueue(request(branch), at(when));
        let cut = vec![state.claim_next(at(when)).unwrap()];
        state.recover(at(when + 30), max_attempts);
        let held = state.note_stall(&cut, Some(Stage::Land), why, at(when + 30));
        assert_eq!(held.is_some(), branch == "zpay-c", "{branch}");
    }
    let (hold, waiting) = state.systemic_hold().unwrap();
    assert!(
        hold.reason.contains("stalled past its limit"),
        "{}",
        hold.reason
    );
    assert_eq!(waiting.len(), 3);
    assert!(
        waiting.iter().all(|entry| entry.attempts == 0),
        "{waiting:?}"
    );
}

#[test]
fn a_batch_stall_or_a_stall_in_no_known_step_ends_the_streak() {
    let mut state = QueueState::default();
    fail(
        &mut state,
        "a",
        Stage::Land,
        github_check("CI", 1, "1111aaaa"),
        0,
    );
    state.enqueue(request("b"), at(1));
    let cut = vec![state.claim_next(at(1)).unwrap()];
    state.recover(at(2), 1);
    assert_eq!(state.note_stall(&cut, None, "stalled", at(2)), None);
    assert_eq!(state.streak, None);
    fail(
        &mut state,
        "c",
        Stage::Land,
        github_check("CI", 1, "1111aaaa"),
        3,
    );
    let batch = [cut[0].clone(), cut[0].clone()];
    assert_eq!(
        state.note_stall(&batch, Some(Stage::Land), "stalled", at(4)),
        None
    );
    assert_eq!(state.streak, None);
}

#[test]
fn causes_leave_out_numbers_and_commits_but_keep_exit_codes() {
    let one = github_check("cargo machete", 883, "0123abcd4567");
    let two = github_check("cargo machete", 889, "89ab0123cdef");
    let marks = [StageMark {
        stage: Stage::Land,
        started_at: at(0),
        ended_at: None,
        passed: None,
    }];
    assert_eq!(Cause::of(&one, &marks), Cause::of(&two, &marks));
    let exit = |code| {
        Failure::new(
            FailureKind::Check,
            format!("test `x` ended with exit {code}"),
        )
    };
    assert_ne!(Cause::of(&exit(101), &marks), Cause::of(&exit(127), &marks));
    let tests = |names: &[&str]| Failure {
        tests: names.iter().map(ToString::to_string).collect(),
        ..exit(101)
    };
    assert_eq!(
        Cause::of(&tests(&["b", "a"]), &marks),
        Cause::of(&tests(&["a", "b"]), &marks)
    );
    assert_ne!(
        Cause::of(&tests(&["a"]), &marks),
        Cause::of(&tests(&["b"]), &marks)
    );
    assert_eq!(Cause::of(&one, &[]), None, "no step known");
    assert_eq!(
        normalise_cause("Exit 1 after 31 min\n\n  at  #12 "),
        "exit 1 after N min\nat #N"
    );
}
