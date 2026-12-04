#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const TIMEOUT: Duration = Duration::from_secs(30);

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(dir: &Path, message: &str) -> String {
    git(dir, &["commit", "-q", "--allow-empty", "-m", message]);
    git(dir, &["rev-parse", "HEAD"])
}

#[tokio::test]
async fn the_landing_commit_is_the_merge_that_took_a_head_in_or_the_head_itself() {
    let dir = tempfile::tempdir().unwrap();
    let top = dir.path();
    git(top, &["init", "-q", "-b", "main"]);
    commit(top, "base");
    // A branch merged in with a merge commit, then main moved on.
    git(top, &["checkout", "-q", "-b", "aura/a"]);
    let merged_head = commit(top, "a");
    git(top, &["checkout", "-q", "main"]);
    commit(top, "beside");
    git(top, &["merge", "-q", "--no-ff", "-m", "merge a", "aura/a"]);
    let merge = git(top, &["rev-parse", "HEAD"]);
    commit(top, "after");
    // A branch that came by a fast-forward, then main moved on.
    let fast_head = commit(top, "fast");
    let tip = commit(top, "later");

    let landing = |head: String| {
        let tip = tip.clone();
        async move { landing_commit(top, &head, &tip, TIMEOUT).await }
    };
    assert_eq!(landing(merged_head).await, Some(merge));
    assert_eq!(landing(fast_head.clone()).await, Some(fast_head));
    assert_eq!(
        landing(tip.clone()).await,
        Some(tip.clone()),
        "the tip itself"
    );
}
