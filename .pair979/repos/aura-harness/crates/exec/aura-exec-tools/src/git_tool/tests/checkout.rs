//! The checkout checks every git tool makes first ([`super::super::checkout`]):
//! a folder without a `.git` of its own, the user's own checkout and,
//! guarded, the queue's target are refused, and nothing changes.

use super::*;
use crate::git_tool::{CheckoutGuard, GitShipTool, GitStartTaskTool};
use crate::sandbox::Sandbox;
use crate::ToolConfig;

/// Every git tool, with arguments it accepts.
fn every_tool() -> Vec<(Box<dyn Tool>, serde_json::Value)> {
    let message = serde_json::json!({"message": "work"});
    vec![
        (Box::new(GitCommitTool), message.clone()),
        (Box::new(GitPushTool), serde_json::json!({})),
        (Box::new(GitCommitPushTool), message.clone()),
        (Box::new(GitShipTool), message),
        (
            Box::new(GitStartTaskTool),
            serde_json::json!({"task": "next"}),
        ),
    ]
}

fn ctx_in(dir: &Path, guard: Option<CheckoutGuard>) -> ToolContext {
    let config = ToolConfig {
        checkout_guard: guard,
        ..ToolConfig::default()
    };
    ToolContext::new(Sandbox::new(dir).unwrap(), config)
}

/// What `git status` and `HEAD` say of `repo`.
async fn state_of(repo: &Path) -> (String, String) {
    (
        git(repo, &["status", "--porcelain"]).await,
        git(repo, &["rev-parse", "HEAD"]).await,
    )
}

#[tokio::test]
async fn every_tool_refuses_a_folder_without_a_git_of_its_own() {
    if !git_available() {
        return;
    }
    // The user's checkout, with an agent folder inside it that lost its
    // `.git`, and someone's uncommitted work.
    let (_parent, repo, origin) = repo_with_bare_origin().await;
    let folder = repo.join("aura_data/worktrees/abcd");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mine.txt"), "mine\n").unwrap();
    std::fs::write(repo.join("theirs.txt"), "theirs\n").unwrap();
    let before = state_of(&repo).await;

    for guard in [None, Some(CheckoutGuard::default())] {
        for (tool, args) in every_tool() {
            let err = tool
                .execute(&ctx_in(&folder, guard.clone()), args)
                .await
                .unwrap_err();
            assert!(
                err.to_string().contains("not a git checkout of its own"),
                "{}: {err}",
                tool.name()
            );
        }
    }
    assert_eq!(state_of(&repo).await, before);
    let pushed = git(&origin, &["for-each-ref", "refs/heads"]).await;
    assert!(pushed.is_empty(), "{pushed}");
}

#[tokio::test]
async fn a_guarded_agent_never_commits_pushes_or_branches_in_the_users_checkout() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_bare_origin().await;
    std::fs::write(repo.join("theirs.txt"), "theirs\n").unwrap();
    let before = state_of(&repo).await;
    let guard = CheckoutGuard {
        shared: vec![repo.clone()],
    };
    for (tool, args) in every_tool() {
        let err = tool
            .execute(&ctx_in(&repo, Some(guard.clone())), args)
            .await
            .unwrap_err();
        assert!(
            err.to_string().contains("the user's own checkout"),
            "{}: {err}",
            tool.name()
        );
    }
    assert_eq!(state_of(&repo).await, before);
    assert_eq!(
        git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "work"
    );
    let pushed = git(&origin, &["for-each-ref", "refs/heads"]).await;
    assert!(pushed.is_empty(), "{pushed}");
}

#[tokio::test]
async fn a_guarded_agent_never_commits_on_the_target() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = repo_with_bare_origin().await;
    git(&repo, &["checkout", "-q", "-b", "main"]).await;
    std::fs::write(repo.join("b.txt"), "b\n").unwrap();
    let guarded = ctx_in(&repo, Some(CheckoutGuard::default()));
    let err = GitCommitTool
        .execute(&guarded, serde_json::json!({"message": "on main"}))
        .await
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("only changes through the merge queue"),
        "{err}"
    );
    assert_eq!(git(&repo, &["status", "--porcelain"]).await, "?? b.txt");

    // Unguarded (the dev loop, a cloud node), a local commit still works.
    let result = GitCommitTool
        .execute(
            &ctx_in(&repo, None),
            serde_json::json!({"message": "on main"}),
        )
        .await
        .unwrap();
    let output = String::from_utf8_lossy(&result.stdout).to_string();
    assert!(output.contains("\"committed\":true"), "{output}");
}
