//! The machine's watchdog on a real node's runner slot: an idle runner
//! reads healthy, a slot taken by a start reads healthy, and the stop
//! before a restart empties the slot but keeps the spec, so the node
//! starts the same runner again when systemd starts it.

use super::queue::{node, repo};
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

    let (clone, _) = repo(dir.path());
    let spec = json!({
        "repo": clone,
        "work": dir.path().join("queue-work"),
        "remote": "origin",
        "owner": "runner:test",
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

    hosted.stop_runner().await;
    let (status, _) = node(&state, "GET", "/v1/queue/page", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "the runner is stopped");
    assert!(
        dir.path().join("merge-queue-runner.json").exists(),
        "a planned stop keeps the spec for the restart"
    );
}
