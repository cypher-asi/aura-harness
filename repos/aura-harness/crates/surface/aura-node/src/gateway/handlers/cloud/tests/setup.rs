//! The project's setup script runs once after a seed, and
//! `GET /v1/workspace/setup` says how it went.

use super::support::{call, cloud_state_in, node_claim, NODE_TOKEN};
use crate::gateway::{create_router, RouterState};
use aura_core_protocol::cloud::NodeRole;
use aura_engine_cloud::delta::{bundle_head, HistoryBundle, SEED_PATH};
use aura_engine_cloud::workspace_setup::{SETUP_PATH, SETUP_SCRIPT};
use axum::body::Body;
use axum::http::{Request, StatusCode};
use std::path::Path;
use std::time::Duration;
use tempfile::TempDir;
use tower::util::ServiceExt;

fn git_in(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}");
}

/// A project of one commit, with `script` as its setup script when
/// given, as the bundle a hub seeds a machine with.
fn project(script: Option<&str>) -> HistoryBundle {
    let dir = tempfile::tempdir().expect("dir");
    git_in(dir.path(), &["init", "-q"]);
    std::fs::write(dir.path().join("README"), "a project").expect("write");
    if let Some(script) = script {
        let path = dir.path().join(SETUP_SCRIPT);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
        std::fs::write(path, script).expect("write");
    }
    git_in(dir.path(), &["add", "-A"]);
    git_in(dir.path(), &["commit", "-q", "-m", "seeded"]);
    bundle_head(dir.path()).expect("bundle")
}

/// A claimed managed node with an empty workspace.
struct Machine {
    state: RouterState,
    data: TempDir,
    workspace: TempDir,
}

fn machine() -> Machine {
    let data = tempfile::tempdir().expect("data");
    let workspace = tempfile::tempdir().expect("workspace");
    let state = cloud_state_in(data.path(), Some(workspace.path().to_owned()));
    let mut claim = node_claim();
    claim.node_id = "aura-vm-0123abcd4567ef890123456789abcdef".into();
    claim.owner = Some("0123abcd".into());
    claim.role = Some(NodeRole::Agent);
    claim.expires_in_secs = Some(3600);
    state.cloud.apply_claim(claim, 8080);
    Machine {
        state,
        data,
        workspace,
    }
}

impl Machine {
    /// Seed the workspace with `bundle` (`upload`), or ask how its seed
    /// stands, as a hub does.
    async fn seed(&self, bundle: &HistoryBundle, upload: bool) -> StatusCode {
        let digest = blake3::hash(&bundle.bytes).to_hex().to_string();
        let request = Request::builder()
            .uri(SEED_PATH)
            .header("authorization", format!("Bearer {NODE_TOKEN}"))
            .header("x-aura-commit", &bundle.commit)
            .header("x-aura-branch", "aura/test-seed")
            .header("x-aura-size", bundle.bytes.len().to_string())
            .header("x-aura-digest", digest);
        let request = if upload {
            let body = Body::from(bundle.bytes.clone());
            request
                .method("POST")
                .header("x-aura-offset", "0")
                .body(body)
        } else {
            request.method("GET").body(Body::empty())
        };
        let router = create_router(self.state.clone());
        let response = router.oneshot(request.expect("request")).await;
        response.expect("response").status()
    }

    async fn setup(&self) -> serde_json::Value {
        let asked = call(&self.state, "GET", SETUP_PATH, Some(NODE_TOKEN), None).await;
        assert_eq!(asked.0, StatusCode::OK);
        asked.1
    }

    /// The setup once its script ended.
    async fn ended(&self) -> serde_json::Value {
        for _ in 0..500 {
            let setup = self.setup().await;
            if setup["state"] != "running" {
                return setup;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the setup did not end");
    }
}

#[tokio::test]
async fn a_seeded_project_runs_its_setup_script_once_and_says_how_it_went() {
    let at = machine();
    let bundle = project(Some("echo ran >> setup-ran.txt\necho tools installed\n"));
    assert_eq!(at.setup().await["state"], "none", "nothing seeded yet");

    assert_eq!(at.seed(&bundle, true).await, StatusCode::NO_CONTENT);
    let running = at.setup().await["state"].clone();
    assert!(running == "running" || running == "done", "{running}");
    let done = at.ended().await;
    assert_eq!(done["state"], "done");
    assert!(done["log"]
        .as_str()
        .expect("log")
        .contains("tools installed"));

    // The hub asks how the seed stands again: no second run.
    assert_eq!(at.seed(&bundle, false).await, StatusCode::NO_CONTENT);
    assert_eq!(at.ended().await["state"], "done");
    let ran = std::fs::read_to_string(at.workspace.path().join("setup-ran.txt"));
    assert_eq!(ran.expect("ran"), "ran\n");
}

#[tokio::test]
async fn a_failing_setup_script_fails_no_seed_and_says_why() {
    let at = machine();
    let bundle = project(Some("echo 'E: no such package'\nexit 3\n"));
    assert_eq!(at.seed(&bundle, true).await, StatusCode::NO_CONTENT);
    let failed = at.ended().await;
    assert_eq!(failed["state"], "failed");
    let reason = failed["reason"].as_str().expect("reason");
    assert!(reason.contains("exit 3"), "{reason}");
    assert!(failed["log"]
        .as_str()
        .expect("log")
        .contains("E: no such package"));
}

#[tokio::test]
async fn a_project_without_the_script_has_no_setup() {
    let at = machine();
    assert_eq!(at.seed(&project(None), true).await, StatusCode::NO_CONTENT);
    assert_eq!(
        at.setup().await,
        serde_json::json!({"state": "none", "secs": 0})
    );
    assert!(!at.data.path().join("cloud-setup.json").exists());
}

#[tokio::test]
async fn a_kept_outcome_is_not_run_again_and_a_cut_off_run_reads_as_failed() {
    let at = machine();
    // What a node leaves when it restarts while the script runs.
    std::fs::write(
        at.data.path().join("cloud-setup.json"),
        r#"{"state":"running"}"#,
    )
    .expect("write");
    let bundle = project(Some("echo ran >> setup-ran.txt\n"));
    assert_eq!(at.seed(&bundle, true).await, StatusCode::NO_CONTENT);
    let kept = at.setup().await;
    assert_eq!(kept["state"], "failed");
    let reason = kept["reason"].as_str().expect("reason");
    assert!(reason.contains("restarted"), "{reason}");
    assert!(!at.workspace.path().join("setup-ran.txt").exists());
}

#[tokio::test]
async fn the_setup_route_needs_the_node_token() {
    let at = machine();
    let (status, _) = call(&at.state, "GET", SETUP_PATH, None, None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (status, _) = call(&at.state, "GET", SETUP_PATH, Some("another-token"), None).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
}
