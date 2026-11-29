//! The merge queue runner a cloud node hosts: nothing runs until the hub
//! starts it, then pushes queued over `/v1/queue/*` land and its page
//! shows them, and a release hands the lease back.

use super::support::{call, claim, cloud_state, NODE_TOKEN};
use axum::http::StatusCode;
use serde_json::json;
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
fn repo(root: &Path) -> (std::path::PathBuf, String) {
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

#[tokio::test]
async fn the_hub_starts_the_runner_queues_a_push_and_reads_it_landed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let state = cloud_state(dir.path());
    claim(&state);
    let (status, _) = call(&state, "GET", "/v1/queue/page", Some(NODE_TOKEN), None).await;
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
    });
    let (status, body) = call(
        &state,
        "POST",
        "/v1/queue/start",
        Some(NODE_TOKEN),
        Some(spec.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["owner"], "runner:test");
    let (status, _) = call(
        &state,
        "POST",
        "/v1/queue/start",
        Some(NODE_TOKEN),
        Some(spec),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "starting the same runner again is fine"
    );

    let push = json!({
        "push": {"branch": "aura/a", "head": head, "remote": "origin"},
        "origin": {},
    });
    let (status, body) = call(
        &state,
        "POST",
        "/v1/queue/entries",
        Some(NODE_TOKEN),
        Some(push),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["kind"], "added");

    let mut merged = false;
    for _ in 0..600 {
        let (_, page) = call(
            &state,
            "GET",
            "/v1/queue/page?finished=10",
            Some(NODE_TOKEN),
            None,
        )
        .await;
        if page["entries"][0]["status"] == "merged" {
            merged = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(merged, "the runner landed the push");

    let (status, body) = call(&state, "POST", "/v1/queue/release", Some(NODE_TOKEN), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, _) = call(&state, "GET", "/v1/queue/page", Some(NODE_TOKEN), None).await;
    assert_eq!(status, StatusCode::CONFLICT, "released: nothing runs");
}
