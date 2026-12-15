use super::*;
use crate::entry::{EntryId, MergeRequest, Origin, QueuedPush};
use crate::state::{Enqueued, RunOutcome};

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_700_000_000 + seconds, 0).unwrap_or_default()
}

fn request(branch: &str, head: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: head.to_string(),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

/// Queue `branch` at a fresh head and run it to `outcome` at `when`.
fn run(state: &mut QueueState, branch: &str, head: &str, outcome: RunOutcome, when: i64) {
    let id = state.enqueue(request(branch, head), at(when)).id().clone();
    let claimed = state.claim_next(at(when)).map(|entry| entry.id);
    assert_eq!(claimed, Some(id.clone()), "{branch} {head} starts");
    state.finish(&id, outcome, at(when));
}

fn fail(state: &mut QueueState, branch: &str, head: &str, when: i64) {
    run(state, branch, head, RunOutcome::Failed("no".into()), when);
}

fn merged() -> RunOutcome {
    RunOutcome::Merged {
        merged: "m".to_string(),
        note: "ok".to_string(),
        pr: None,
    }
}

fn claimed_branch(state: &mut QueueState, when: i64) -> Option<String> {
    state.claim_next(at(when)).map(|entry| entry.branch)
}

#[test]
fn one_failure_does_not_wait() {
    let mut state = QueueState::default();
    fail(&mut state, "a", "h1", 0);
    assert_eq!(state.retry_at("a"), None);
    state.enqueue(request("a", "h2"), at(1));
    assert_eq!(claimed_branch(&mut state, 1).as_deref(), Some("a"));
}

#[test]
fn a_branch_failing_twice_in_a_row_waits_before_it_starts_again() {
    let mut state = QueueState::default();
    fail(&mut state, "a", "h1", 0);
    fail(&mut state, "a", "h2", 10);
    assert_eq!(state.retry_at("a"), Some(at(10) + RETRY_BASE));
    let added = state.enqueue(request("a", "h3"), at(11));
    let waiting = state.entries.iter().find(|e| &e.id == added.id());
    let detail = waiting.and_then(|e| e.detail.clone()).unwrap_or_default();
    assert!(detail.contains("failed 2 times in a row"), "{detail}");
    assert_eq!(claimed_branch(&mut state, 69), None, "not before its time");
    assert_eq!(claimed_branch(&mut state, 70).as_deref(), Some("a"));
}

#[test]
fn the_wait_doubles_and_stops_at_the_cap() {
    let mut state = QueueState::default();
    let mut waits = Vec::new();
    let mut when = 0;
    for n in 0..10 {
        fail(&mut state, "a", &format!("h{n}"), when);
        if let Some(retry) = state.retry_at("a") {
            waits.push((retry - at(when)).num_minutes());
            when = (retry - at(0)).num_seconds();
        }
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30, 30]);
}

#[test]
fn a_merge_resets_the_count() {
    let mut state = QueueState::default();
    fail(&mut state, "a", "h1", 0);
    fail(&mut state, "a", "h2", 1);
    assert!(state.retry_at("a").is_some());
    run(&mut state, "a", "h3", merged(), 100);
    assert_eq!(state.retry_at("a"), None);
    fail(&mut state, "a", "h4", 101);
    assert_eq!(state.retry_at("a"), None, "one failure since the merge");
}

#[test]
fn a_throttled_branch_does_not_hold_up_another() {
    let mut state = QueueState::default();
    fail(&mut state, "a", "h1", 0);
    fail(&mut state, "a", "h2", 1);
    state.enqueue(request("a", "h3"), at(2));
    state.enqueue(request("b", "h1"), at(3));
    assert_eq!(
        state.claim_batch(5, at(4)).len(),
        1,
        "only b, in a batch too"
    );
    assert_eq!(state.running().map(|e| e.branch.as_str()), Some("b"));
}

#[test]
fn pushes_during_the_wait_keep_one_queued_entry() {
    let mut state = QueueState::default();
    fail(&mut state, "a", "h1", 0);
    fail(&mut state, "a", "h2", 1);
    let first = state.enqueue(request("a", "n0"), at(2)).id().clone();
    for n in 1..10 {
        let again = state.enqueue(request("a", &format!("n{n}")), at(2 + n));
        assert_eq!(again, Enqueued::Updated(first.clone()));
    }
    let queued: Vec<&EntryId> = state
        .entries
        .iter()
        .filter(|e| e.status == MergeStatus::Queued)
        .map(|e| &e.id)
        .collect();
    assert_eq!(queued, [&first]);
    assert_eq!(state.entries.len(), 3);
}
