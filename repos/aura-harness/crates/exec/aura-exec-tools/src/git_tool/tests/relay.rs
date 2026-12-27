//! `publish_branch`: the hub putting a cloud machine's branch on
//! `origin` from the project's own clone.

use super::*;
use crate::git_tool::{publish_branch, Published};

const BRANCH: &str = "aura/fix-rus1";

fn policy() -> PushPolicy {
    PushPolicy::single(Duration::from_secs(20))
}

/// Commit a change to `file` on the branch checked out in `repo`.
async fn commit(repo: &Path, file: &str, message: &str) -> String {
    std::fs::write(repo.join(file), message).unwrap();
    git_commit_impl(repo, message, Duration::from_secs(10))
        .await
        .expect("commit");
    git(repo, &["rev-parse", "HEAD"]).await
}

async fn tip(origin: &Path, branch: &str) -> String {
    git(origin, &["rev-parse", &format!("refs/heads/{branch}")]).await
}

/// The project's clone with `main` on `origin` at its seed commit and
/// the member's first commit, on `work`, published as [`BRANCH`].
/// Returns (parent dir, repo, origin, seed, the member's commit).
async fn published_once() -> (
    TempDir,
    std::path::PathBuf,
    std::path::PathBuf,
    String,
    String,
) {
    let (parent, repo, origin) = repo_with_bare_origin().await;
    let seed = git(&repo, &["rev-parse", "HEAD"]).await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    git(&repo, &["config", "aura.target", "main"]).await;
    let first = commit(&repo, "member.txt", "the member's first commit").await;
    let how = publish_branch(&repo, BRANCH, &first, policy()).await;
    assert_eq!(how.expect("publish"), Published::Pushed);
    (parent, repo, origin, seed, first)
}

#[tokio::test]
async fn a_new_branch_is_pushed_then_fast_forwarded_and_never_moved_back() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin, _seed, first) = published_once().await;
    assert_eq!(tip(&origin, BRANCH).await, first);
    assert_eq!(
        git(&repo, &["rev-parse", "--abbrev-ref", "HEAD"]).await,
        "work",
        "the branch checked out in the project is left alone"
    );
    assert_eq!(git(&repo, &["status", "--porcelain"]).await, "");

    let again = publish_branch(&repo, BRANCH, &first, policy()).await;
    assert_eq!(again.expect("publish again"), Published::AlreadyThere);

    let second = commit(&repo, "member.txt", "the member's second commit").await;
    let forward = publish_branch(&repo, BRANCH, &second, policy()).await;
    assert_eq!(forward.expect("fast-forward"), Published::Pushed);
    assert_eq!(tip(&origin, BRANCH).await, second);

    let older = publish_branch(&repo, BRANCH, &first, policy()).await;
    assert_eq!(older.expect("an older head"), Published::AlreadyThere);
    assert_eq!(tip(&origin, BRANCH).await, second, "never moved back");
}

#[tokio::test]
async fn a_branch_holding_only_the_queues_merge_is_replaced() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin, seed, first) = published_once().await;
    // The target moves on, and the queue leaves its tested merge of the
    // two on the member's branch.
    git(&repo, &["checkout", "-q", "-b", "landed", &seed]).await;
    let landed = commit(&repo, "landed.txt", "another member's landing").await;
    git(&repo, &["push", "-q", "origin", "HEAD:refs/heads/main"]).await;
    git(&repo, &["merge", "-q", "--no-ff", "--no-edit", &first]).await;
    let merge = git(&repo, &["rev-parse", "HEAD"]).await;
    let spec = format!("HEAD:refs/heads/{BRANCH}");
    git(&repo, &["push", "-q", "origin", &spec]).await;
    assert_eq!(tip(&origin, BRANCH).await, merge);

    // The machine never saw that merge: its next commit sits on its own.
    git(&repo, &["checkout", "-q", "work"]).await;
    let second = commit(&repo, "member.txt", "a fix after the failed run").await;
    let how = publish_branch(&repo, BRANCH, &second, policy()).await;
    assert_eq!(how.expect("publish"), Published::Replaced);
    assert_eq!(tip(&origin, BRANCH).await, second);
    assert_eq!(
        tip(&origin, "main").await,
        landed,
        "the target is untouched"
    );
}

#[tokio::test]
async fn a_branch_holding_someone_elses_commit_is_refused_and_left_as_it_was() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin, _seed, first) = published_once().await;
    git(&repo, &["checkout", "-q", "-b", "other", &first]).await;
    let theirs = commit(&repo, "theirs.txt", "a reviewer's commit").await;
    let spec = format!("HEAD:refs/heads/{BRANCH}");
    git(&repo, &["push", "-q", "origin", &spec]).await;

    git(&repo, &["checkout", "-q", "work"]).await;
    let second = commit(&repo, "member.txt", "the member's second commit").await;
    let err = publish_branch(&repo, BRANCH, &second, policy())
        .await
        .unwrap_err();
    let GitToolError::RemoteDiverged { branch, commits } = &err else {
        panic!("expected a refusal, got {err:?}");
    };
    assert_eq!(branch, BRANCH);
    assert_eq!(commits, &[theirs[..12].to_string()]);
    assert_eq!(tip(&origin, BRANCH).await, theirs, "nothing was pushed");
}

#[tokio::test]
async fn the_target_and_protected_branches_are_never_published() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin, seed, first) = published_once().await;
    git(&repo, &["config", "aura.target", "trunk"]).await;
    for branch in ["main", "master", "trunk"] {
        let err = publish_branch(&repo, branch, &first, policy())
            .await
            .unwrap_err();
        assert!(
            matches!(err, GitToolError::ProtectedBranch { .. }),
            "{branch}: {err:?}"
        );
    }
    assert_eq!(tip(&origin, "main").await, seed);
    let refs = git(&origin, &["for-each-ref", "--format=%(refname)"]).await;
    assert!(
        !refs.contains("trunk") && !refs.contains("master"),
        "{refs}"
    );
}

#[tokio::test]
async fn only_a_commit_the_project_has_is_published_and_only_to_an_origin() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin, _seed, first) = published_once().await;
    let unknown = "0123456789abcdef0123456789abcdef01234567";
    for head in [unknown, &first[..12], "HEAD", "work"] {
        let err = publish_branch(&repo, "aura/other-rus1", head, policy())
            .await
            .unwrap_err();
        assert!(
            matches!(err, GitToolError::InvalidArg { name: "head", .. }),
            "{head}: {err:?}"
        );
    }
    let refs = git(&origin, &["for-each-ref", "--format=%(refname)"]).await;
    assert!(!refs.contains("aura/other-rus1"), "{refs}");

    git(&repo, &["remote", "remove", "origin"]).await;
    let err = publish_branch(&repo, BRANCH, &first, policy())
        .await
        .unwrap_err();
    assert!(matches!(err, GitToolError::NoOrigin), "{err:?}");
}

#[tokio::test]
async fn a_cloud_grant_refuses_another_origin_or_an_extra_push_destination() {
    use aura_exec_merge_queue::{credentials::GitToken, forge::RepoSlug};
    if !git_available() {
        return;
    }
    let (_dir, repo, _origin) = repo_with_bare_origin().await;
    let url = "https://github.com/acme/project.git";
    let grant = crate::git_tool::GithubGrant {
        repo: RepoSlug::from_remote_url(url).unwrap(),
        token: GitToken::new("ghs_dummy").unwrap(),
    };
    assert!(grant.verify_origin(&repo).await.is_err());
    git(&repo, &["remote", "set-url", "origin", url]).await;
    grant.verify_origin(&repo).await.expect("single origin");
    git(&repo, &["remote", "set-url", "--push", "origin", url]).await;
    git(
        &repo,
        &[
            "remote",
            "set-url",
            "--add",
            "--push",
            "origin",
            "https://github.com/acme/other.git",
        ],
    )
    .await;
    assert!(grant.verify_origin(&repo).await.is_err());
    let head = git(&repo, &["rev-parse", "HEAD"]).await;
    let error = grant
        .publish(&repo, BRANCH, &head, policy())
        .await
        .unwrap_err();
    assert!(matches!(
        error,
        GitToolError::InvalidArg { name: "origin", .. }
    ));
    assert!(!std::fs::read_to_string(repo.join(".git/config"))
        .unwrap()
        .contains("ghs_dummy"));
}
