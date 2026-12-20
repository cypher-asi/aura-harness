//! `GET /v1/workspace/branch-bundle`: a branch of a workspace without
//! `origin`, handed to the hub as a bundle.

use super::support::{claim, cloud_state, cloud_state_in, NODE_TOKEN};
use crate::config::NodeConfig;
use crate::gateway::{create_router, RouterState};
use aura_engine_cloud::delta::{
    bundle_head, fetch_shipped, has_commit, BRANCH_BUNDLE_PATH, BRANCH_COUNT_HEADER,
    BRANCH_TIP_HEADER, SHIPPED_REFS,
};
use aura_engine_cloud::workspace::HUB_HEAD_REF;
use axum::body::Body;
use axum::http::{HeaderMap, Request, StatusCode};
use std::path::{Path, PathBuf};
use tower::util::ServiceExt;

const BRANCH: &str = "aura/re-re36";

fn git_in(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git");
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, file: &str, text: &str) -> String {
    std::fs::write(dir.join(file), text).expect("write");
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "-q", "-m", text]);
    git_in(dir, &["rev-parse", "HEAD"])
}

/// The hub's project with one commit, and a workspace seeded from its
/// bundle the way a managed node's is: no remote, the agent's branch at
/// the seeded commit, which [`HUB_HEAD_REF`] marks. Returns (project,
/// workspace, the seeded commit).
fn seeded(root: &Path) -> (PathBuf, PathBuf, String) {
    let project = root.join("project");
    std::fs::create_dir(&project).expect("mkdir");
    git_in(&project, &["init", "-q"]);
    let seed = commit(&project, "a.rs", "seeded");
    let bundle = root.join("seed.bundle");
    std::fs::write(&bundle, bundle_head(&project).expect("bundle").bytes).expect("write");

    let ws = root.join("workspace");
    std::fs::create_dir(&ws).expect("mkdir");
    git_in(&ws, &["init", "-q", "--template="]);
    git_in(&ws, &["bundle", "unbundle", bundle.to_str().expect("path")]);
    git_in(&ws, &["checkout", "-q", "-b", BRANCH, &seed, "--"]);
    git_in(&ws, &["update-ref", HUB_HEAD_REF, &seed]);
    assert_eq!(
        git_in(&ws, &["remote"]),
        "",
        "no origin, as on a managed slot"
    );
    (project, ws, seed)
}

async fn get(
    state: &RouterState,
    branch: &str,
    token: Option<&str>,
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let uri = format!("{BRANCH_BUNDLE_PATH}?branch={branch}");
    let mut request = Request::builder().method("GET").uri(uri);
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let response = create_router(state.clone())
        .oneshot(request.body(Body::empty()).expect("request"))
        .await
        .expect("response");
    let (status, headers) = (response.status(), response.headers().clone());
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body");
    (status, headers, bytes.to_vec())
}

fn header<'a>(headers: &'a HeaderMap, name: &str) -> &'a str {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
}

#[tokio::test]
async fn a_shipped_branch_reaches_the_hubs_project_as_the_same_commits() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (project, ws, _seed) = seeded(dir.path());
    let first = commit(&ws, "b.rs", "the member's commit");
    let state = cloud_state_in(dir.path(), Some(ws.clone()));
    claim(&state);

    let (status, headers, bytes) = get(&state, BRANCH, Some(NODE_TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, BRANCH_TIP_HEADER), first);
    assert_eq!(header(&headers, BRANCH_COUNT_HEADER), "1");
    let bundle = dir.path().join("out.bundle");
    std::fs::write(&bundle, bytes).expect("write");
    assert!(
        !has_commit(&project, &first),
        "the hub's project lacks the commit until it takes the bundle"
    );
    fetch_shipped(&project, &bundle, BRANCH, &first).expect("the hub takes the bundle");
    let kept = format!("{SHIPPED_REFS}/{BRANCH}");
    assert_eq!(git_in(&project, &["rev-parse", &kept]), first);
    assert!(has_commit(&project, &first));

    // A task branch made beside it carries both commits.
    git_in(&ws, &["checkout", "-q", "-b", "aura/next-task-re36"]);
    let second = commit(&ws, "c.rs", "the next task");
    let (status, headers, _) = get(&state, "aura/next-task-re36", Some(NODE_TOKEN)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(header(&headers, BRANCH_TIP_HEADER), second);
    assert_eq!(header(&headers, BRANCH_COUNT_HEADER), "2");

    assert_eq!(git_in(&ws, &["status", "--porcelain"]), "");
    assert!(
        std::fs::read_dir(ws.join(".git"))
            .expect("git dir")
            .filter_map(Result::ok)
            .all(|e| !e.file_name().to_string_lossy().starts_with("aura-branch-")),
        "the scratch bundle is gone"
    );
}

#[tokio::test]
async fn a_branch_with_nothing_past_the_seed_has_no_bundle() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (_project, ws, _seed) = seeded(dir.path());
    let state = cloud_state_in(dir.path(), Some(ws));
    claim(&state);
    let (status, _, bytes) = get(&state, BRANCH, Some(NODE_TOKEN)).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert!(bytes.is_empty());
}

#[tokio::test]
async fn only_the_agents_own_existing_branches_are_bundled_and_only_for_the_hub() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (_project, ws, seed) = seeded(dir.path());
    git_in(&ws, &["branch", "main", &seed]);
    commit(&ws, "b.rs", "the member's commit");
    let state = cloud_state_in(dir.path(), Some(ws.clone()));
    claim(&state);

    for not_the_agents in ["main", "-x", "aura/..%2Fmain", "aura/a%20b", "aura/a%3Bid"] {
        let (status, _, _) = get(&state, not_the_agents, Some(NODE_TOKEN)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{not_the_agents}");
    }
    let (status, _, _) = get(&state, "aura/no-such-re36", Some(NODE_TOKEN)).await;
    assert_eq!(status, StatusCode::CONFLICT);
    for token in [None, Some("another-token")] {
        let (status, _, bytes) = get(&state, BRANCH, token).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        assert!(bytes.len() < 512, "no bundle without the node token");
    }

    // A workspace that does not say what the hub seeded sends nothing:
    // its whole history would go otherwise.
    git_in(&ws, &["update-ref", "-d", HUB_HEAD_REF]);
    let (status, _, _) = get(&state, BRANCH, Some(NODE_TOKEN)).await;
    assert_eq!(status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn other_nodes_serve_no_branch_bundle() {
    let dir = tempfile::tempdir().expect("tempdir");
    let mut state = cloud_state(dir.path());
    state.cloud = crate::cloud_node::CloudNode::new(&NodeConfig::default());
    state.config.require_auth = false;
    state.config.cloud_node = false;
    let (status, _, _) = get(&state, BRANCH, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn recall_lists_task_tips_beyond_the_seed_and_refuses_detached_commits() {
    let dir = tempfile::tempdir().unwrap();
    let (_, ws, _) = seeded(dir.path());
    let state = cloud_state_in(dir.path(), Some(ws.clone()));
    claim(&state);
    let list = || {
        super::support::call(
            &state,
            "GET",
            "/v1/workspace/recall-branches",
            Some(NODE_TOKEN),
            None,
        )
    };
    assert_eq!(list().await, (StatusCode::OK, serde_json::json!([])));
    git_in(&ws, &["checkout", "-qb", "aura/task"]);
    let tip = commit(&ws, "change", "draft");
    git_in(&ws, &["checkout", "-q", BRANCH]);
    assert_eq!(
        list().await,
        (StatusCode::OK, serde_json::json!([["aura/task", tip]]))
    );
    git_in(&ws, &["checkout", "--detach"]);
    commit(&ws, "other", "detached");
    assert_eq!(list().await.0, StatusCode::CONFLICT);
}
