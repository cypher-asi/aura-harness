//! Commit credit on every commit path: `git_commit`, `git_commit_push`
//! and `git_ship` author as the credit says and add each co-author once.

use super::*;
use crate::git_tool::{git_commit_credited, git_commit_push_impl, git_ship_impl, ShipRequest};
use aura_core_types::commit_credit::{CommitCredit, GitPerson};

fn credit() -> CommitCredit {
    CommitCredit {
        author: Some(GitPerson {
            name: "RUS207 (aura)".to_string(),
            email: "361822694+cypher-asi-aura[bot]@users.noreply.github.com".to_string(),
        }),
        co_authors: vec![GitPerson {
            name: "n3o".to_string(),
            email: "4242+real-n3o@users.noreply.github.com".to_string(),
        }],
    }
}

const TRAILER: &str = "Co-authored-by: n3o <4242+real-n3o@users.noreply.github.com>";

/// The last commit's author and committer, and its message.
async fn last(repo: &Path) -> (String, String, String) {
    let who = git(repo, &["log", "-1", "--format=%an <%ae>|%cn <%ce>"]).await;
    let (author, committer) = who.trim().split_once('|').unwrap();
    let message = git(repo, &["log", "-1", "--format=%B"]).await;
    (author.to_string(), committer.to_string(), message)
}

fn assert_credited(author: &str, committer: &str, message: &str) {
    assert_eq!(
        author,
        "RUS207 (aura) <361822694+cypher-asi-aura[bot]@users.noreply.github.com>"
    );
    assert_ne!(committer, author, "the committer stays git's own");
    assert_eq!(message.matches(TRAILER).count(), 1, "{message}");
}

#[tokio::test]
async fn git_commit_authors_as_the_agent_and_credits_the_user_once() {
    if !git_available() {
        return;
    }
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    std::fs::write(dir.path().join("a.txt"), "a").unwrap();
    let credit = credit();
    let message = format!("Add a\n\n{TRAILER}");
    git_commit_credited(dir.path(), &message, Some(&credit), Duration::from_secs(10))
        .await
        .unwrap()
        .unwrap();
    let (author, committer, message) = last(dir.path()).await;
    assert_credited(&author, &committer, &message);
}

#[tokio::test]
async fn without_credit_a_commit_is_as_before() {
    if !git_available() {
        return;
    }
    let dir = TempDir::new().unwrap();
    init_repo(dir.path()).await;
    std::fs::write(dir.path().join("a.txt"), "a").unwrap();
    git_commit_credited(dir.path(), "Add a", None, Duration::from_secs(10))
        .await
        .unwrap()
        .unwrap();
    let (author, committer, message) = last(dir.path()).await;
    assert_eq!(author, committer);
    assert!(!message.contains("Co-authored-by"), "{message}");
}

#[tokio::test]
async fn git_commit_push_credits_its_commit() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = repo_with_bare_origin().await;
    std::fs::write(repo.join("b.txt"), "b").unwrap();
    let credit = credit();
    let outcome = git_commit_push_impl(
        &repo,
        "Add b",
        to_branch("work"),
        Duration::from_secs(10),
        PushPolicy::single(Duration::from_secs(20)),
        Some(&credit),
    )
    .await
    .unwrap();
    assert!(outcome.commit_sha.is_some());
    let (author, committer, message) = last(&repo).await;
    assert_credited(&author, &committer, &message);
}

#[tokio::test]
async fn git_ship_credits_its_commit() {
    if !git_available() {
        return;
    }
    let (_parent, repo, _origin) = repo_with_bare_origin().await;
    std::fs::write(repo.join("c.txt"), "c").unwrap();
    let credit = credit();
    let request = ShipRequest {
        message: "Add c",
        target: "main",
        push: PushTarget::default(),
        timeout: Duration::from_secs(20),
        push_policy: PushPolicy::single(Duration::from_secs(20)),
        task: None,
        credit: Some(&credit),
    };
    let shipped = git_ship_impl(&repo, request).await.unwrap();
    assert!(shipped.commit.is_some());
    let (author, committer, message) = last(&repo).await;
    assert_credited(&author, &committer, &message);
}
