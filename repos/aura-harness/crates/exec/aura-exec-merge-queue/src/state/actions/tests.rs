use super::*;
use crate::entry::{MergeRequest, Origin, QueuedPush};
use crate::state::RunOutcome;

fn at(seconds: i64) -> DateTime<Utc> {
    DateTime::from_timestamp(1_700_000_000 + seconds, 0).unwrap_or_default()
}

fn queue(branches: &[&str]) -> QueueState {
    let mut state = QueueState::default();
    for (n, branch) in branches.iter().enumerate() {
        state.enqueue(
            MergeRequest {
                push: QueuedPush {
                    branch: (*branch).to_string(),
                    head: format!("h{n}"),
                    remote: Some("origin".to_string()),
                },
                origin: Origin::default(),
            },
            at(i64::try_from(n).unwrap_or_default()),
        );
    }
    state
}

fn id(state: &QueueState, branch: &str) -> EntryId {
    state
        .entries
        .iter()
        .find(|entry| entry.branch == branch)
        .map_or_else(|| panic!("{branch}"), |entry| entry.id.clone())
}

fn next(state: &mut QueueState, now: i64) -> String {
    state
        .claim_next(at(now))
        .map_or_else(String::new, |entry| entry.branch)
}

#[test]
fn a_failed_entry_requeued_runs_again_at_the_end() {
    let mut state = queue(&["a", "b"]);
    let a = id(&state, "a");
    state.claim_next(at(10));
    state.finish(&a, RunOutcome::Failed("tests failed".into()), at(11));
    let done = state.act(&QueueAction::Requeue { id: a.clone() }, "COO2", at(12));
    let entry = done
        .unwrap_or_else(|e| panic!("{e}"))
        .entry
        .unwrap_or_else(|| panic!("entry"));
    assert_eq!(entry.status, MergeStatus::Queued);
    assert!(entry.failure.is_none());
    assert!(entry.detail.unwrap_or_default().contains("COO2"));
    assert_eq!(next(&mut state, 13), "b", "b was first in line");
    let b = id(&state, "b");
    state.finish(&b, RunOutcome::Failed("x".into()), at(14));
    assert_eq!(next(&mut state, 15), "a", "then the requeued one");
}

#[test]
fn a_cancelled_entry_never_runs_and_one_under_test_is_never_touched() {
    let mut state = queue(&["a", "b"]);
    let (a, b) = (id(&state, "a"), id(&state, "b"));
    state.claim_next(at(10));
    for action in [
        QueueAction::Cancel { id: a.clone() },
        QueueAction::Prioritize { id: a.clone() },
        QueueAction::Requeue { id: a.clone() },
    ] {
        assert!(
            state.act(&action, "user", at(11)).is_err(),
            "{action:?} on a run"
        );
    }
    let done = state.act(&QueueAction::Cancel { id: b.clone() }, "user", at(12));
    assert!(done.is_ok());
    state.finish(&a, RunOutcome::Failed("x".into()), at(13));
    assert_eq!(next(&mut state, 14), "", "b was cancelled");
    let cancelled = state.entries.iter().find(|e| e.id == b).map(|e| e.status);
    assert_eq!(cancelled, Some(MergeStatus::Failed));
}

#[test]
fn a_prioritized_entry_runs_next() {
    let mut state = queue(&["a", "b", "c"]);
    let c = id(&state, "c");
    assert!(state
        .act(&QueueAction::Prioritize { id: c }, "COO2", at(5))
        .is_ok());
    assert_eq!(next(&mut state, 6), "c");
}

#[test]
fn an_unparked_entry_runs_while_main_is_still_broken() {
    let mut state = queue(&["a"]);
    let a = id(&state, "a");
    if let Some(entry) = state.entries.first_mut() {
        entry.parked_at = Some("tip".to_string());
    }
    assert_eq!(next(&mut state, 1), "", "parked");
    assert!(state
        .act(&QueueAction::Unpark { id: a.clone() }, "user", at(2))
        .is_ok());
    assert!(
        state
            .act(&QueueAction::Unpark { id: a }, "user", at(3))
            .is_err(),
        "not parked now"
    );
    assert_eq!(next(&mut state, 4), "a");
}

#[test]
fn a_hold_stops_new_runs_until_resumed() {
    let mut state = queue(&["a", "b"]);
    state.claim_next(at(1));
    let hold = QueueAction::Hold {
        reason: "main is being fixed".to_string(),
    };
    assert!(state.act(&hold, "COO2", at(2)).is_ok());
    let a = id(&state, "a");
    state.finish(&a, RunOutcome::Failed("x".into()), at(3));
    assert_eq!(next(&mut state, 4), "", "held: b waits");
    assert!(state.claim_batch(4, at(4)).is_empty(), "no batch either");
    assert!(state.act(&QueueAction::Resume, "user", at(5)).is_ok());
    assert!(
        state.act(&QueueAction::Resume, "user", at(6)).is_err(),
        "nothing to resume"
    );
    assert_eq!(next(&mut state, 7), "b");
}

#[test]
fn a_hold_survives_a_save() {
    let mut state = queue(&["a"]);
    let hold = QueueAction::Hold {
        reason: String::new(),
    };
    assert!(state.act(&hold, "user", at(1)).is_ok());
    let text = serde_json::to_string(&state).unwrap_or_default();
    let back: QueueState = serde_json::from_str(&text).unwrap_or_default();
    assert_eq!(back.paused.map(|p| p.by), Some("user".to_string()));
    let action: QueueAction = serde_json::from_str(r#"{"action":"prioritize","id":"q3"}"#)
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(matches!(action, QueueAction::Prioritize { .. }));
}
