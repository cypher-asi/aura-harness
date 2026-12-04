//! `git_ship`'s pre-ship check against a real origin: the target's
//! `preship` runs on the merged branch before the push, a failure pushes
//! nothing, and a branch can't change the check that gates it.

use super::*;
use crate::git_tool::{git_ship_impl, ShipRequest};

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

/// [`repo_with_bare_origin`] whose `main` on origin names a pre-ship
/// check that fails while `bad.txt` is there and writes the base it was
/// given next to the repo.
async fn repo_with_preship() -> (TempDir, std::path::PathBuf, std::path::PathBuf) {
    let (parent, repo, origin) = repo_with_bare_origin().await;
    let seen = parent.path().join("preship-base");
    std::fs::create_dir_all(repo.join(".aura")).unwrap();
    std::fs::write(
        repo.join(".aura/merge-queue.toml"),
        format!(
            "preship = 'test ! -f bad.txt && echo \"$AURA_QUEUE_BASE\" > \"{}\"'\n",
            seen.display()
        ),
    )
    .unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "queue config"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    (parent, repo, origin)
}

async fn origin_has_work(origin: &Path) -> bool {
    let out = Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", "refs/heads/work"])
        .current_dir(origin)
        .output()
        .await
        .unwrap();
    out.status.success()
}

async fn origin_main(origin: &Path) -> String {
    let out = Command::new("git")
        .args(["rev-parse", "refs/heads/main"])
        .current_dir(origin)
        .output()
        .await
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[tokio::test]
async fn a_branch_that_fails_the_preship_check_is_not_pushed() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_preship().await;
    std::fs::write(repo.join("bad.txt"), "x").unwrap();
    let err = git_ship_impl(&repo, request("bad")).await.unwrap_err();
    assert!(
        matches!(err, GitToolError::PreshipFailed { ref target, .. } if target == "main"),
        "{err:?}"
    );
    assert!(err.to_string().contains("call git_ship again"), "{err}");
    assert!(!origin_has_work(&origin).await, "nothing is pushed");
}

#[tokio::test]
async fn a_branch_that_passes_is_pushed_and_the_check_got_the_target_as_its_base() {
    if !git_available() {
        return;
    }
    let (parent, repo, origin) = repo_with_preship().await;
    std::fs::write(repo.join("good.txt"), "x").unwrap();
    let shipped = git_ship_impl(&repo, request("good")).await.unwrap();
    assert!(origin_has_work(&origin).await);
    let said = shipped.preship.clone().unwrap();
    assert!(said.contains("passed"), "{said}");
    let base = std::fs::read_to_string(parent.path().join("preship-base")).unwrap();
    assert_eq!(base.trim(), origin_main(&origin).await);
    assert!(shipped.to_json()["preship"].is_string());
}

#[tokio::test]
async fn the_check_comes_from_the_target_not_the_branch() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_preship().await;
    // The branch turns its own check off; the target's still runs.
    std::fs::write(repo.join(".aura/merge-queue.toml"), "batch = 1\n").unwrap();
    std::fs::write(repo.join("bad.txt"), "x").unwrap();
    let err = git_ship_impl(&repo, request("sneaky")).await.unwrap_err();
    assert!(matches!(err, GitToolError::PreshipFailed { .. }), "{err:?}");
    assert!(!origin_has_work(&origin).await);
}

#[tokio::test]
async fn a_target_without_a_preship_check_ships_as_before() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_bare_origin().await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    std::fs::write(repo.join("bad.txt"), "x").unwrap();
    let shipped = git_ship_impl(&repo, request("plain")).await.unwrap();
    assert!(shipped.preship.is_none());
    assert!(origin_has_work(&origin).await);
}

#[tokio::test]
async fn a_preship_check_that_does_not_finish_lets_the_ship_go_on() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = repo_with_bare_origin().await;
    std::fs::create_dir_all(repo.join(".aura")).unwrap();
    std::fs::write(repo.join(".aura/merge-queue.toml"), "preship = 'sleep 5'\n").unwrap();
    git(&repo, &["add", "-A"]).await;
    git(&repo, &["commit", "-qm", "slow check"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    git(&repo, &["fetch", "-q", "origin", "main"]).await;
    let said = crate::git_tool::preship::check_preship_within(
        &repo,
        "main",
        Duration::from_secs(20),
        Duration::from_millis(200),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(said.contains("did not finish"), "{said}");
    assert!(said.contains("timed out"), "{said}");
}
