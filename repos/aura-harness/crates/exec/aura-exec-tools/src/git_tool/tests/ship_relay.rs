//! `git_ship` in a workspace without `origin` that has a hub: the hub
//! publishes the branch during the call, or the ship fails.

use super::*;
use crate::git_tool::{git_ship_through, GitShipTool, ShipHooks, ShipRelay, ShipRequest};
use aura_exec_merge_queue::QueuedPush;
use std::sync::{Arc, Mutex};

const BRANCH: &str = "aura/fix-rus1";

/// A hub that answers every ask with `answer`, keeping what it was asked.
struct Hub {
    answer: Result<Option<String>, String>,
    asked: Mutex<Vec<(String, String)>>,
}

impl Hub {
    fn answering(answer: Result<Option<String>, String>) -> Arc<Self> {
        Arc::new(Self {
            answer,
            asked: Mutex::new(Vec::new()),
        })
    }
}

#[async_trait::async_trait]
impl ShipRelay for Hub {
    async fn publish(&self, branch: &str, head: &str) -> Result<Option<String>, String> {
        let mut asked = self.asked.lock().unwrap();
        asked.push((branch.to_string(), head.to_string()));
        self.answer.clone()
    }
}

fn request(message: &str) -> ShipRequest<'_> {
    ShipRequest {
        message,
        target: "main",
        push: PushTarget::default(),
        timeout: Duration::from_secs(20),
        push_policy: PushPolicy::single(Duration::from_secs(20)),
        task: None,
        credit: None,
    }
}

/// A workspace as a managed machine has it: no remote, on the agent's
/// branch, with a change not yet committed.
async fn seeded_workspace() -> TempDir {
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    git(dir.path(), &["checkout", "-q", "-b", BRANCH]).await;
    std::fs::write(dir.path().join("seed.txt"), b"s").unwrap();
    git_commit_impl(dir.path(), "seed", Duration::from_secs(10))
        .await
        .unwrap();
    std::fs::write(dir.path().join("fix.txt"), b"f").unwrap();
    dir
}

#[tokio::test]
async fn a_ship_without_origin_is_queued_from_the_remote_its_hub_published_to() {
    if !git_available() {
        return;
    }
    let dir = seeded_workspace().await;
    let hub = Hub::answering(Ok(Some("origin".to_string())));
    let hooks = ShipHooks {
        preship: None,
        relay: Some(hub.as_ref()),
    };
    let shipped = git_ship_through(dir.path(), request("the fix"), hooks)
        .await
        .expect("shipped");
    let head = git(dir.path(), &["rev-parse", "HEAD"]).await;
    assert_eq!(
        *hub.asked.lock().unwrap(),
        [(BRANCH.to_string(), head.clone())],
        "asked once, after the commit"
    );
    let json = shipped.to_json();
    assert_eq!(json["pushed"], true);
    assert!(json.get("queued").unwrap().is_null());
    assert_eq!(json["queue_status"], "unconfirmed");
    assert_eq!(json["outcome"], "branch_published");
    assert_eq!(json["remote"], "origin");
    let marker = QueuedPush::from_tool_output(&json.to_string()).unwrap();
    assert_eq!(marker.remote.as_deref(), Some("origin"));
    assert_eq!((marker.branch.as_str(), marker.head), (BRANCH, head));
}

#[tokio::test]
async fn a_hubs_project_without_a_remote_keeps_the_local_landing() {
    if !git_available() {
        return;
    }
    let dir = seeded_workspace().await;
    let hub = Hub::answering(Ok(None));
    let hooks = ShipHooks {
        preship: None,
        relay: Some(hub.as_ref()),
    };
    let shipped = git_ship_through(dir.path(), request("the fix"), hooks)
        .await
        .expect("shipped");
    let json = shipped.to_json();
    assert_eq!(json["pushed"], false);
    let marker = QueuedPush::from_tool_output(&json.to_string()).unwrap();
    assert_eq!(marker.remote, None);
}

#[tokio::test]
async fn a_ship_its_hub_did_not_publish_fails_with_nothing_queued_and_the_commit_kept() {
    if !git_available() {
        return;
    }
    let dir = seeded_workspace().await;
    let hub = Hub::answering(Err("the push to origin was not authorized".to_string()));
    let sandbox = crate::sandbox::Sandbox::new(dir.path()).unwrap();
    let mut ctx = ToolContext::new(sandbox, crate::ToolConfig::default());
    ctx.ship_relay = Some(hub.clone());
    let err = GitShipTool
        .execute(&ctx, serde_json::json!({"message": "the fix"}))
        .await
        .expect_err("a ship nothing published must not succeed");
    let said = err.to_string();
    assert!(said.contains("not shipped"), "{said}");
    assert!(said.contains("nothing was queued"), "{said}");
    assert!(said.contains("was not authorized"), "{said}");
    assert!(
        QueuedPush::from_tool_output(&said).is_none(),
        "no queue marker in a failure"
    );
    // The work is committed on the branch, so the next ship has it.
    assert_eq!(git(dir.path(), &["status", "--porcelain"]).await, "");
    assert_eq!(
        git(dir.path(), &["log", "-1", "--format=%s"]).await,
        "the fix"
    );
    assert_eq!(hub.asked.lock().unwrap().len(), 1);

    // The next ship, with the hub back, publishes that same commit.
    let head = git(dir.path(), &["rev-parse", "HEAD"]).await;
    let back = Hub::answering(Ok(Some("origin".to_string())));
    ctx.ship_relay = Some(back.clone());
    let result = GitShipTool
        .execute(&ctx, serde_json::json!({"message": "again"}))
        .await
        .expect("shipped");
    let output = String::from_utf8_lossy(&result.stdout).to_string();
    let marker = QueuedPush::from_tool_output(&output).unwrap();
    assert_eq!(marker.remote.as_deref(), Some("origin"));
    assert_eq!(marker.head, head);
    assert_eq!(*back.asked.lock().unwrap(), [(BRANCH.to_string(), head)]);
}
