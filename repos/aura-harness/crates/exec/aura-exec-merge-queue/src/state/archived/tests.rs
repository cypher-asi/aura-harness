#![allow(clippy::unwrap_used)]

use crate::entry::{MergeRequest, Origin, QueuedPush};
use crate::state::{QueueState, RunOutcome};
use chrono::{Duration, Utc};

const OWNER: &str = "runner:a1";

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

/// A runner that landed `a`, `b` and `c`, a minute apart.
fn runner_with_three_landings() -> QueueState {
    let start = Utc::now();
    let mut runner = QueueState::default();
    for (n, branch) in ["a", "b", "c"].into_iter().enumerate() {
        let at = start + Duration::minutes(i64::try_from(n).unwrap());
        runner.enqueue(push(branch), at);
        let id = runner.claim_next(at).unwrap().id;
        let merged = RunOutcome::Merged {
            merged: format!("m-{branch}"),
            note: String::new(),
            pr: None,
        };
        runner.finish(&id, merged, at);
    }
    runner
}

#[test]
fn an_archived_landing_the_runner_sends_again_is_not_taken_in_twice() {
    let runner = runner_with_three_landings();
    let mut hub = QueueState::default();
    hub.mirror(runner.entries.clone(), OWNER, Utc::now());
    assert_eq!(hub.entries.len(), 3);

    // The hub keeps 2 finished entries: `a` goes to its history file.
    let taken = hub.take_archivable(2);
    assert_eq!(taken.len(), 1);
    assert_eq!(taken[0].branch, "a");

    // The runner still lists all three on its page.
    let imported = hub.mirror(runner.entries.clone(), OWNER, Utc::now());
    let branches: Vec<&str> = hub.entries.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(branches, ["b", "c"], "`a` stays in the history only");
    assert!(imported.added.is_empty());
    assert!(hub.take_archivable(2).is_empty(), "nothing archived twice");
}

#[test]
fn a_landing_newer_than_the_archive_is_still_taken_in() {
    let runner = runner_with_three_landings();
    let mut hub = QueueState::default();
    hub.mirror(runner.entries[..1].to_vec(), OWNER, Utc::now());
    hub.take_archivable(0);
    hub.mirror(runner.entries.clone(), OWNER, Utc::now());
    let branches: Vec<&str> = hub.entries.iter().map(|e| e.branch.as_str()).collect();
    assert_eq!(branches, ["b", "c"], "finished after `a`, so new here");
}

#[test]
fn the_archive_mark_round_trips_and_an_old_file_has_none() {
    let runner = runner_with_three_landings();
    let mut hub = QueueState::default();
    hub.mirror(runner.entries.clone(), OWNER, Utc::now());
    hub.take_archivable(1);
    assert!(hub.archived_through.is_some());
    let text = serde_json::to_string(&hub).unwrap();
    let back: QueueState = serde_json::from_str(&text).unwrap();
    assert_eq!(back, hub);
    let old: QueueState =
        serde_json::from_str(r#"{"version":1,"next_seq":1,"entries":[]}"#).unwrap();
    assert_eq!(old.archived_through, None);
}
