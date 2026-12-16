#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;
use crate::entry::{EntryId, MergeRequest, Origin, QueuedPush};
use chrono::Duration;

const OWNER: &str = "runner:m1";

fn push(branch: &str) -> MergeRequest {
    MergeRequest {
        push: QueuedPush {
            branch: branch.to_string(),
            head: format!("{branch}1"),
            remote: Some("origin".to_string()),
        },
        origin: Origin::default(),
    }
}

/// A hub and a runner that both have `a` and `b` waiting, under the same
/// ids.
fn hub_and_runner(now: DateTime<Utc>) -> (QueueState, QueueState) {
    let (mut hub, mut runner) = (QueueState::default(), QueueState::default());
    for branch in ["a", "b"] {
        hub.enqueue(push(branch), now);
        runner.enqueue(push(branch), now);
    }
    (hub, runner)
}

fn status(state: &QueueState, branch: &str) -> Option<MergeStatus> {
    state
        .entries
        .iter()
        .find(|entry| entry.branch == branch)
        .map(|entry| entry.status)
}

fn cancel(id: &str) -> QueueAction {
    QueueAction::Cancel {
        id: EntryId::new(id),
    }
}

#[test]
fn a_cancel_the_runner_cant_be_told_of_is_made_here_and_kept_for_it() {
    let now = Utc::now();
    let (mut hub, _) = hub_and_runner(now);

    let acted = hub.act_unsent(&cancel("q1"), "COO2", now).unwrap();

    assert!(acted.said.starts_with("q1 cancelled"), "{}", acted.said);
    assert!(
        acted.said.contains("told when it answers"),
        "{}",
        acted.said
    );
    assert_eq!(
        status(&hub, "a"),
        Some(MergeStatus::Failed),
        "the tab shows it"
    );
    let kept = Unsent {
        action: cancel("q1"),
        by: "COO2".to_string(),
        branch: "a".to_string(),
        head: "a1".to_string(),
        at: now,
    };
    assert_eq!(hub.unsent, [kept]);
}

#[test]
fn kept_changes_survive_a_restart_through_the_queue_file() {
    let now = Utc::now();
    let (mut hub, _) = hub_and_runner(now);
    hub.act_unsent(&cancel("q1"), "COO2", now).unwrap();
    let text = serde_json::to_string(&hub).unwrap();
    let back: QueueState = serde_json::from_str(&text).unwrap();
    assert_eq!(back.unsent, hub.unsent);
    let old: QueueState =
        serde_json::from_str(r#"{"version":1,"next_seq":1,"entries":[]}"#).unwrap();
    assert!(old.unsent.is_empty(), "files from before load");
}

#[test]
fn only_a_change_to_an_entry_is_kept_and_a_refused_one_is_not() {
    let now = Utc::now();
    let (mut hub, _) = hub_and_runner(now);
    let hold = QueueAction::Hold {
        reason: "main is being fixed".to_string(),
    };
    hub.act_unsent(&hold, "COO2", now).unwrap();
    assert!(hub.unsent.is_empty(), "a hold is matched on every poll");
    let requeue = QueueAction::Requeue {
        id: EntryId::new("q2"),
    };
    assert!(hub.act_unsent(&requeue, "COO2", now).is_err(), "b waits");
    assert!(hub.unsent.is_empty());
}

#[test]
fn a_cancel_the_runner_made_is_kept_no_longer_and_stays() {
    let now = Utc::now();
    let (mut hub, mut runner) = hub_and_runner(now);
    hub.act_unsent(&cancel("q1"), "COO2", now).unwrap();
    let sent = hub.unsent[0].clone();
    runner.act(&sent.action, &sent.by, now).unwrap();

    assert!(!hub.delivered(&sent, Delivery::Made, now));

    assert!(hub.unsent.is_empty());
    let later = now + Duration::minutes(1);
    hub.mirror(runner.entries.clone(), OWNER, later);
    assert_eq!(status(&hub, "a"), Some(MergeStatus::Failed));
    let next = runner.claim_next(later).map(|entry| entry.branch);
    assert_eq!(next.as_deref(), Some("b"), "the runner never runs a");
}

#[test]
fn a_cancel_the_runner_refused_for_a_push_it_ran_is_undone_so_the_mirror_follows_it() {
    let now = Utc::now();
    let (mut hub, mut runner) = hub_and_runner(now);
    hub.act_unsent(&cancel("q1"), "COO2", now).unwrap();
    // The runner woke and started `a` before the cancel reached it.
    let started = now + Duration::seconds(10);
    runner.claim_next(started).unwrap();
    let sent = hub.unsent[0].clone();
    assert!(runner.act(&sent.action, &sent.by, started).is_err());

    let refused = Delivery::Refused {
        theirs: Some(MergeStatus::Running),
    };
    assert!(hub.delivered(&sent, refused, started));

    assert!(hub.unsent.is_empty());
    assert_eq!(status(&hub, "a"), Some(MergeStatus::Queued));
    hub.mirror(runner.entries.clone(), OWNER, started);
    let a = &hub.entries[0];
    assert_eq!(a.status, MergeStatus::Running, "as the runner has it");
    assert_eq!(a.tested_by.as_deref(), Some(OWNER));
}

#[test]
fn a_refused_cancel_of_a_push_the_runner_lacks_or_failed_stays() {
    let now = Utc::now();
    let (mut hub, _) = hub_and_runner(now);
    hub.act_unsent(&cancel("q1"), "COO2", now).unwrap();
    hub.act_unsent(&cancel("q2"), "COO2", now).unwrap();
    let (lacked, failed) = (hub.unsent[0].clone(), hub.unsent[1].clone());

    let none = Delivery::Refused { theirs: None };
    assert!(!hub.delivered(&lacked, none, now));
    let finished = Delivery::Refused {
        theirs: Some(MergeStatus::Failed),
    };
    assert!(!hub.delivered(&failed, finished, now));

    assert!(hub.unsent.is_empty());
    assert_eq!(status(&hub, "a"), Some(MergeStatus::Failed));
    assert_eq!(status(&hub, "b"), Some(MergeStatus::Failed));
}

#[test]
fn a_hand_back_of_the_whole_queue_forgets_what_was_kept() {
    let now = Utc::now();
    let (mut hub, _) = hub_and_runner(now);
    assert!(!hub.forget_unsent(), "nothing kept");
    hub.act_unsent(&cancel("q1"), "COO2", now).unwrap();
    assert!(hub.forget_unsent());
    assert!(hub.unsent.is_empty());
    assert_eq!(
        status(&hub, "a"),
        Some(MergeStatus::Failed),
        "the cancel stays"
    );
}
