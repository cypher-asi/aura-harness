//! The merge queue runner a cloud node hosts: nothing runs until the hub
//! starts it, then pushes queued over `/v1/queue/*` land, its page shows
//! them and each run's log reads back, and a release hands the lease back.
//! A node started again with the spec it kept runs the runner on its own.

use super::support::{call, claim, cloud_state, NODE_TOKEN};
use crate::gateway::RouterState;
use axum::http::StatusCode;
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .expect("git runs");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A bare origin with `main` and a pushed branch `aura/a`, and the
/// machine's clone of it. Returns the clone and the branch's head.
pub(super) fn repo(root: &Path) -> (std::path::PathBuf, String) {
    let origin = root.join("origin.git");
    let origin_path = origin.to_str().expect("utf-8 path");
    git(root, &["init", "-q", "--bare", "-b", "main", origin_path]);
    let seed = root.join("seed");
    std::fs::create_dir_all(&seed).expect("seed");
    git(&seed, &["init", "-q", "-b", "main"]);
    std::fs::write(seed.join("README"), "hello\n").expect("write");
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-qm", "seed"]);
    git(&seed, &["remote", "add", "origin", origin_path]);
    git(&seed, &["push", "-q", "origin", "main"]);
    git(&seed, &["checkout", "-q", "-b", "aura/a"]);
    std::fs::write(seed.join("a.txt"), "a\n").expect("write");
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-qm", "a"]);
    git(&seed, &["push", "-q", "origin", "aura/a"]);
    let head = git(&seed, &["rev-parse", "HEAD"]);
    let clone = root.join("machine");
    git(
        root,
        &[
            "clone",
            "-q",
            origin_path,
            clone.to_str().expect("utf-8 path"),
        ],
    );
    (clone, head)
}

/// `call` with the node's token, the way the hub sends it.
pub(super) async fn node(
    state: &RouterState,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    call(state, method, uri, Some(NODE_TOKEN), body).await
}

/// Whether the runner's page shows its first entry merged within 30 s.
async fn landed(state: &RouterState) -> bool {
    for _ in 0..600 {
        let (_, page) = node(state, "GET", "/v1/queue/page?finished=10", None).await;
        if page["entries"][0]["status"] == "merged" {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn the_hub_starts_the_runner_queues_a_push_and_reads_it_landed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let (status, _) = node(&state, "GET", "/v1/queue/page", None).await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "no runner before the hub starts one"
    );
    let (status, _) = call(&state, "GET", "/v1/queue/page", Some("wrong"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (clone, head) = repo(dir.path());
    let spec = json!({
        "repo": clone,
        "work": dir.path().join("queue-work"),
        "remote": "origin",
        "owner": "runner:test",
        "checks": "unconfined",
    });
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["owner"], "runner:test");
    let (status, _) = node(&state, "POST", "/v1/queue/start", Some(spec)).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "starting the same runner again is fine"
    );

    let push = json!({
        "push": {"branch": "aura/a", "head": head, "remote": "origin"},
        "origin": {},
    });
    let (status, body) = node(&state, "POST", "/v1/queue/entries", Some(push)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kind"], "added");
    assert!(landed(&state).await, "the runner landed the push");
    let id = body["id"].clone();
    let (status, log) = node(&state, "POST", "/v1/queue/log", Some(json!({"id": id}))).await;
    assert_eq!(status, StatusCode::OK, "{log}");
    let text = log["text"].as_str().unwrap_or_default();
    assert!(text.contains("aura/a") && text.contains("landed"), "{text}");
    let missing = json!({"id": "q99"});
    let (status, _) = node(&state, "POST", "/v1/queue/log", Some(missing)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, body) = node(&state, "POST", "/v1/queue/release", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = node(&state, "GET", "/v1/queue/page", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "released: nothing runs");
}

/// Whether the runner's first entry shows `status` within 30 s.
pub(super) async fn shows(state: &RouterState, status: &str) -> bool {
    for _ in 0..600 {
        let (_, page) = node(state, "GET", "/v1/queue/page?finished=10", None).await;
        if page["entries"][0]["status"] == status {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

/// Give main of `repo`'s origin a check that waits for a file that never
/// comes, and fetch it into the machine's `clone`.
pub(super) fn never_ending_check(root: &Path, clone: &Path) {
    let seed = root.join("seed");
    git(&seed, &["checkout", "-q", "main"]);
    std::fs::create_dir_all(seed.join(".aura")).expect("mkdir");
    let never = root.join("never");
    let config = format!(
        "test = 'while [ ! -f \"{}\" ]; do sleep 0.05; done'\n",
        never.display()
    );
    std::fs::write(seed.join(".aura/merge-queue.toml"), config).expect("write");
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-qm", "slow check"]);
    git(&seed, &["push", "-q", "origin", "main"]);
    git(clone, &["fetch", "-q", "origin"]);
}

#[tokio::test]
async fn a_node_shutting_down_puts_its_run_back_uncharged() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    state.stop_queue_runner().await;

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
    let push = json!({
        "push": {"branch": "aura/a", "head": head, "remote": "origin"},
        "origin": {},
    });
    let (status, body) = node(&state, "POST", "/v1/queue/entries", Some(push)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(shows(&state, "running").await, "the run started");

    state.stop_queue_runner().await;

    let (status, _) = node(&state, "GET", "/v1/queue/page", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "stopped: nothing runs");
    let store = aura_exec_merge_queue::QueueStore::new(clone.join(".git").join("aura"));
    let (saved, _) = store.load().expect("the queue file reads");
    let entry = &saved.entries[0];
    assert_eq!(entry.status, aura_exec_merge_queue::MergeStatus::Queued);
    assert_eq!(entry.attempts, 0, "a shutdown costs no attempt");
}

#[tokio::test]
async fn a_restart_replaces_a_runner_stuck_on_a_run_that_landed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let (status, _) = node(&state, "POST", "/v1/queue/restart", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "no runner to restart");

    let (clone, head) = repo(dir.path());
    // Main's check waits for a file that never comes: the run never ends.
    let seed = dir.path().join("seed");
    never_ending_check(dir.path(), &clone);
    let spec = json!({
        "repo": clone,
        "work": dir.path().join("queue-work"),
        "remote": "origin",
        "owner": "runner:test",
        "checks": "unconfined",
    });
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec.clone())).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let push = json!({
        "push": {"branch": "aura/a", "head": head, "remote": "origin"},
        "origin": {},
    });
    let (status, body) = node(&state, "POST", "/v1/queue/entries", Some(push)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(shows(&state, "running").await, "the run started");
    // Its landing reached main, but the runner never saw the run end.
    git(&seed, &["merge", "-q", "--no-edit", "aura/a"]);
    git(&seed, &["push", "-q", "origin", "main"]);

    // Starting it again only answers with the stuck runner.
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["entries"][0]["status"], "running");

    let (status, body) = node(&state, "POST", "/v1/queue/restart", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["owner"], "runner:test");
    assert!(
        shows(&state, "merged").await,
        "the new runner recorded it merged"
    );
    let (status, _) = node(&state, "POST", "/v1/queue/release", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_drained_runner_starts_nothing_until_the_hub_ends_the_drain() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let hold = json!({"hold_secs": 600});
    let (status, _) = node(&state, "POST", "/v1/queue/drain", Some(hold.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "no runner to drain");

    let (clone, head) = repo(dir.path());
    let spec = json!({
        "repo": clone,
        "work": dir.path().join("queue-work"),
        "remote": "origin",
        "owner": "runner:test",
        "checks": "unconfined",
    });
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.get("drained").is_none(), "not drained: not said");
    let (status, body) = node(&state, "POST", "/v1/queue/drain", Some(hold)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body, json!(true), "an idle runner is drained at once");
    let push = json!({
        "push": {"branch": "aura/a", "head": head, "remote": "origin"},
        "origin": {},
    });
    let (status, body) = node(&state, "POST", "/v1/queue/entries", Some(push)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    let (_, page) = node(&state, "GET", "/v1/queue/page", None).await;
    assert_eq!(page["drained"], true);
    assert_eq!(page["entries"][0]["status"], "queued", "nothing started");

    let end = json!({"hold_secs": 0});
    let (status, body) = node(&state, "POST", "/v1/queue/drain", Some(end)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(landed(&state).await, "it lands once the drain ends");
    let (status, _) = node(&state, "POST", "/v1/queue/release", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_preship_job_is_started_read_and_unknown_ids_are_not_found() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let (clone, head) = repo(dir.path());
    let ask = json!({
        "branch": "aura/a",
        "head": head,
        "base": head,
        "reference": "refs/aura-preship/aura/a",
    });
    let (status, _) = node(&state, "POST", "/v1/queue/preship", Some(ask.clone())).await;
    assert_eq!(status, StatusCode::CONFLICT, "no runner to ask");

    let spec = json!({
        "repo": clone,
        "work": dir.path().join("queue-work"),
        "remote": "origin",
        "owner": "runner:test",
        "checks": "unconfined",
    });
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, job) = node(&state, "POST", "/v1/queue/preship", Some(ask)).await;
    assert_eq!(status, StatusCode::OK, "{job}");
    assert_eq!(job["state"], "waiting");
    let path = format!(
        "/v1/queue/preship/{}",
        job["id"].as_str().unwrap_or_default()
    );
    let mut read = json!(null);
    for _ in 0..200 {
        let (status, body) = node(&state, "GET", &path, None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        read = body;
        if read["state"] != "waiting" && read["state"] != "running" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(
        read["state"], "unfinished",
        "no scratch ref was pushed: {read}"
    );

    let (status, _) = node(&state, "GET", "/v1/queue/preship/p999", None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = node(&state, "POST", "/v1/queue/release", None).await;
    assert_eq!(status, StatusCode::OK);
}

#[tokio::test]
async fn a_node_restarted_with_a_saved_spec_serves_the_queue_routes() {
    let dir = tempfile::tempdir().expect("tempdir");
    let saved = dir.path().join("merge-queue-runner.json");
    let (clone, head) = repo(dir.path());
    let spec = json!({
        "repo": clone,
        "work": dir.path().join("queue-work"),
        "remote": "origin",
        "owner": "runner:test",
        "checks": "unconfined",
    });
    {
        let state = cloud_state(dir.path());
        claim(&state);
        let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec.clone())).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(saved.exists(), "the node kept the runner's spec");
        // The process ends without a release, as on a reboot or a crash.
        let running = state.queue.lock().await.take().expect("a runner");
        running.stop().await;
    }

    let state = cloud_state(dir.path());
    let resumed = super::super::resume_saved_runner(&state).expect("the start at boot");
    claim(&state);
    resumed.await.expect("the start at boot ended");
    let (status, page) = node(&state, "GET", "/v1/queue/page", None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    assert_eq!(page["owner"], "runner:test");
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec)).await;
    assert_eq!(status, StatusCode::OK, "the hub's start finds it: {body}");

    let push = json!({
        "push": {"branch": "aura/a", "head": head, "remote": "origin"},
        "origin": {},
    });
    let (status, body) = node(&state, "POST", "/v1/queue/entries", Some(push)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(landed(&state).await, "the runner started at boot lands");

    let (status, _) = node(&state, "POST", "/v1/queue/release", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!saved.exists(), "a released runner doesn't start at boot");
    let again = super::super::resume_saved_runner(&state).expect("the start at boot");
    again.await.expect("ended");
    let (status, _) = node(&state, "GET", "/v1/queue/page", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "nothing runs");
}

/// The hub turning the checks' jail on or off starts the same runner
/// again with its checks where it says, and keeps that for the next boot.
#[tokio::test]
async fn a_start_that_only_moves_the_checks_restarts_the_runner() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let (clone, _) = repo(dir.path());
    let spec = |checks: &str| {
        json!({
            "repo": clone,
            "work": dir.path().join("queue-work"),
            "remote": "origin",
            "owner": "runner:test",
            "checks": checks,
        })
    };
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec("unconfined"))).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = node(&state, "POST", "/v1/queue/start", Some(spec("jail"))).await;
    assert_eq!(status, StatusCode::OK, "the same runner, jailed: {body}");
    let running = state.queue.lock().await.clone().expect("a runner");
    assert_eq!(
        running.spec().checks,
        aura_exec_merge_queue::runner::CheckConfinement::Jail
    );
    let saved =
        std::fs::read_to_string(dir.path().join("merge-queue-runner.json")).expect("the kept spec");
    assert!(saved.contains("\"jail\""), "{saved}");
    let (status, _) = node(&state, "POST", "/v1/queue/release", None).await;
    assert_eq!(status, StatusCode::OK);
}
