//! The member's `git_checkpoint` tool (R6.3): saves to its own
//! `refs/aura/wip/...` ref, never to a branch, and needs a caller.

use super::*;
use crate::git_tool::tools_checkpoint::GitCheckpointTool;
use crate::sandbox::Sandbox;
use crate::tool::{Tool, ToolContext};
use crate::ToolConfig;
use aura_core_types::AgentId;

async fn run(repo: &Path, caller: Option<AgentId>) -> (bool, serde_json::Value, String) {
    let mut ctx = ToolContext::new(Sandbox::new(repo).unwrap(), ToolConfig::default());
    ctx.caller_agent_id = caller;
    let result = GitCheckpointTool
        .execute(&ctx, serde_json::json!({}))
        .await
        .expect("the tool answers");
    let stdout = String::from_utf8_lossy(&result.stdout).to_string();
    let stderr = String::from_utf8_lossy(&result.stderr).to_string();
    let parsed = serde_json::from_str(&stdout).unwrap_or(serde_json::Value::Null);
    (result.ok, parsed, format!("{stdout}{stderr}"))
}

#[tokio::test]
async fn git_checkpoint_saves_to_the_members_ref_and_then_has_nothing_new() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("member");
    git(&repo, &["checkout", "-q", "-b", "aura/task-ab12"]);
    write(&repo, "lib.rs", "fn main() { work() }\n");
    let member = AgentId::new([0xab; 32]);
    let wanted = wip_ref(&member.to_hex(), "aura/task-ab12");

    let (ok, saved, said) = run(&repo, Some(member)).await;
    assert!(ok, "{said}");
    assert_eq!(saved["saved"], true);
    assert_eq!(saved["ref"], wanted.as_str());
    assert_eq!(saved["branch"], "aura/task-ab12");
    assert_eq!(saved["changed_files"], 1);
    assert_eq!(saved["unchanged"], false);
    let on_origin = git(&fixture.origin, &["rev-parse", &wanted]);
    assert_eq!(saved["checkpoint"], on_origin.as_str());
    let branches = git(&fixture.origin, &["branch", "--list"]);
    assert!(
        !branches.contains("aura/task-ab12"),
        "no branch push: {branches}"
    );

    let (ok, again, said) = run(&repo, Some(member)).await;
    assert!(ok, "{said}");
    assert_eq!(again["unchanged"], true, "{said}");
    assert_eq!(again["checkpoint"], on_origin.as_str());
}

#[tokio::test]
async fn git_checkpoint_without_a_caller_saves_nothing() {
    if !git_available() {
        return;
    }
    let fixture = Fixture::new();
    let repo = fixture.clone_as("member");
    let (ok, _, said) = run(&repo, None).await;
    assert!(!ok, "{said}");
    assert!(said.contains("no agent to save for"), "{said}");
}
