//! The machine's watchdog on a real node's runner slot: an idle runner
//! reads healthy, a slot taken by a start reads healthy, and the stop
//! before a restart empties the slot but keeps the spec, so the node
//! starts the same runner again when systemd starts it, and charges the
//! run it cut off one attempt.

use super::queue::{never_ending_check, node, repo, shows};
use super::support::{claim, cloud_state};
use crate::gateway::handlers::cloud::queue_watchdog::{HostedRunner, Watched, RESTART_AFTER};
use axum::http::StatusCode;
use serde_json::json;

#[tokio::test]
async fn the_watchdog_reads_the_hosted_runner_and_its_stop_keeps_the_spec() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let hosted = HostedRunner(state.clone());
    assert_eq!(hosted.renewal_waited(), None, "no runner yet");

    let (clone, head) = repo(dir.path());
    never_ending_check(dir.path(), &clone);
    let spec = json!({
        "repo": clone,
        "work": dir.path().join("queue-work"),
        "remote": "origin",
        "owner": "runner:test",
        "checks": "unconfined",
    });
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let waited = hosted.renewal_waited().expect("a runner is hosted");
    assert!(
        waited < RESTART_AFTER,
        "an idle runner is healthy: {waited:?}"
    );

    {
        let _starting = state.queue.lock().await;
        assert_eq!(hosted.renewal_waited(), None, "a slot taken reads healthy");
    }

    let push = json!({
        "push": {"branch": "aura/a", "head": head, "remote": "origin"},
        "origin": {},
    });
    let (status, body) = node(&state, "POST", "/v1/queue/entries", Some(push)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(shows(&state, "running").await, "the run started");

    hosted.stop_runner().await;
    let (status, _) = node(&state, "GET", "/v1/queue/page", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "the runner is stopped");
    assert!(
        dir.path().join("merge-queue-runner.json").exists(),
        "the watchdog's stop keeps the spec for the restart"
    );
    let store = aura_exec_merge_queue::QueueStore::new(clone.join(".git").join("aura"));
    let (saved, _) = store.load().expect("the queue file reads");
    let entry = &saved.entries[0];
    assert_eq!(entry.status, aura_exec_merge_queue::MergeStatus::Queued);
    assert_eq!(entry.attempts, 1, "a watchdog restart costs one attempt");
}
