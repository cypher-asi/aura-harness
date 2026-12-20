//! A workspace where git has no identity (a managed cloud machine's
//! seeded checkout) still commits and ships, as the credit's author.

use super::*;
use crate::git_tool::{git_commit_credited, git_ship_impl, ShipRequest};
use aura_core_types::commit_credit::{CommitCredit, GitPerson};

const AGENT: &str = "RUS1027 (aura) <361822694+cypher-asi-aura[bot]@users.noreply.github.com>";

fn credit() -> CommitCredit {
    CommitCredit {
        author: Some(GitPerson {
            name: "RUS1027 (aura)".to_string(),
            email: "361822694+cypher-asi-aura[bot]@users.noreply.github.com".to_string(),
        }),
        co_authors: Vec::new(),
    }
}

/// Take git's identity away in `repo`, whatever the machine's own config
/// says: an empty name is refused as a missing one is.
async fn forget_identity(repo: &Path) {
    git(repo, &["config", "user.name", ""]).await;
    let unknown = Command::new("git")
        .args(["var", "GIT_COMMITTER_IDENT"])
        .env_remove("GIT_COMMITTER_NAME")
        .current_dir(repo)
        .output()
        .await
        .expect("git var");
    assert!(!unknown.status.success(), "git still has an identity");
}

/// The author and committer of `rev`.
async fn who(repo: &Path, rev: &str) -> (String, String) {
    let who = git(repo, &["log", "-1", "--format=%an <%ae>|%cn <%ce>", rev]).await;
    let (author, committer) = who.split_once('|').unwrap();
    (author.to_string(), committer.to_string())
}

#[tokio::test]
async fn a_commit_without_a_git_identity_is_made_as_the_credited_agent() {
    if !git_available() {
        return;
    }
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    forget_identity(dir.path()).await;
    std::fs::write(dir.path().join("a.txt"), "a").unwrap();
    let credit = credit();
    git_commit_credited(dir.path(), "Add a", Some(&credit), Duration::from_secs(10))
        .await
        .expect("the commit is made")
        .expect("a commit");
    let (author, committer) = who(dir.path(), "HEAD").await;
    assert_eq!(author, AGENT);
    assert_eq!(committer, AGENT);
    // Nothing was written to the repository's config.
    assert_eq!(
        git(dir.path(), &["config", "--local", "user.name"]).await,
        ""
    );
}

#[tokio::test]
async fn a_commit_with_neither_identity_nor_credit_is_made_as_aura_agent() {
    if !git_available() {
        return;
    }
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    forget_identity(dir.path()).await;
    std::fs::write(dir.path().join("a.txt"), "a").unwrap();
    git_commit_credited(dir.path(), "Add a", None, Duration::from_secs(10))
        .await
        .expect("the commit is made")
        .expect("a commit");
    let (author, committer) = who(dir.path(), "HEAD").await;
    assert_eq!(author, "aura-agent <aura-agent@localhost>");
    assert_eq!(committer, author);
}

#[tokio::test]
async fn a_configured_identity_stays_the_committer() {
    if !git_available() {
        return;
    }
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    std::fs::write(dir.path().join("a.txt"), "a").unwrap();
    let credit = credit();
    git_commit_credited(dir.path(), "Add a", Some(&credit), Duration::from_secs(10))
        .await
        .unwrap()
        .unwrap();
    let (author, committer) = who(dir.path(), "HEAD").await;
    assert_eq!(author, AGENT);
    assert_eq!(committer, "Aura Test <aura-test@example.com>");
}

#[tokio::test]
async fn a_ship_without_a_git_identity_commits_and_merges_as_the_agent() {
    if !git_available() {
        return;
    }
    let (_parent, repo, origin) = repo_with_bare_origin().await;
    // `main` moves on origin, so the ship's pull makes a merge commit.
    git(&repo, &["push", "-q", "origin", "work:main"]).await;
    let other = origin.with_file_name("other");
    let url = origin.to_string_lossy().to_string();
    git(
        &repo,
        &["clone", "-q", "-b", "main", &url, &other.to_string_lossy()],
    )
    .await;
    for (k, v) in [("user.email", "o@example.com"), ("user.name", "Other")] {
        git(&other, &["config", k, v]).await;
    }
    std::fs::write(other.join("m.txt"), "main\n").unwrap();
    git(&other, &["add", "-A"]).await;
    git(&other, &["commit", "-qm", "main moves"]).await;
    git(&other, &["push", "-q", "origin", "main"]).await;

    forget_identity(&repo).await;
    std::fs::write(repo.join("b.txt"), "b").unwrap();
    let credit = credit();
    let request = ShipRequest {
        message: "Add b",
        target: "main",
        push: PushTarget::default(),
        timeout: Duration::from_secs(20),
        push_policy: PushPolicy::single(Duration::from_secs(20)),
        task: None,
        credit: Some(&credit),
    };
    let shipped = git_ship_impl(&repo, request).await.expect("shipped");
    assert_eq!(shipped.pulled, "merged origin/main");
    let commit = shipped.commit.expect("a commit");
    assert_eq!(who(&repo, &commit).await, (AGENT.into(), AGENT.into()));
    // The merge of the target is the agent's too.
    assert_ne!(shipped.head, commit);
    assert_eq!(
        who(&repo, &shipped.head).await,
        (AGENT.into(), AGENT.into())
    );
}
