//! A merge commit credits the entry's agent as author and the user as
//! co-author; the queue stays its committer.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use crate::support;

use aura_core_types::commit_credit::{CommitCredit, GitPerson};
use aura_exec_merge_queue::{GitIntegrator, Limits, MergeQueue, Origin};
use std::sync::Arc;
use support::*;

const BOT: &str = "361822694+cypher-asi-aura[bot]@users.noreply.github.com";
const USER: &str = "4242+real-n3o@users.noreply.github.com";

/// Push `aura/a` and then move `main` on past where it left, so the
/// queue lands it with a merge commit.
fn diverged_push(world: &World) -> aura_exec_merge_queue::MergeRequest {
    let request = agent_pushes(world, "aura/a", "a.txt", "a\n");
    git(
        &world.agent,
        &["checkout", "-q", "-B", "other", "origin/main"],
    );
    commit(&world.agent, "m.txt", "m\n");
    git(&world.agent, &["push", "-q", "origin", "other:main"]);
    request
}

#[tokio::test]
async fn a_merge_commit_credits_its_agent_and_the_user() {
    if !has_git() {
        return;
    }
    let world = world();
    let repo = repo(&world).await;
    let integrator = GitIntegrator::new(repo.clone(), QueueConfig::unchecked("main")).with_credit(
        Arc::new(|code: Option<&str>| {
            Some(CommitCredit {
                author: Some(GitPerson {
                    name: format!("{} (aura)", code?),
                    email: BOT.to_string(),
                }),
                co_authors: vec![GitPerson {
                    name: "n3o".to_string(),
                    email: USER.to_string(),
                }],
            })
        }),
    );
    let queue = MergeQueue::open(repo, Arc::new(integrator), Limits::default())
        .await
        .unwrap();
    let processor = queue.processor().await.unwrap().unwrap();
    let mut request = diverged_push(&world);
    request.origin = Origin {
        agent_name: Some("RUS207".to_string()),
        ..Origin::default()
    };
    queue.enqueue(request).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);

    let who = git(
        &world.origin,
        &["log", "-1", "--format=%an <%ae>|%cn", "main"],
    );
    assert_eq!(
        who.trim(),
        format!("RUS207 (aura) <{BOT}>|aura merge queue")
    );
    let message = git(&world.origin, &["log", "-1", "--format=%B", "main"]);
    let trailer = format!("Co-authored-by: n3o <{USER}>");
    assert_eq!(message.matches(&trailer).count(), 1, "{message}");
}

#[tokio::test]
async fn without_credit_a_merge_is_the_queues_as_before() {
    if !has_git() {
        return;
    }
    let world = world();
    let (queue, processor) = queue(&world, QueueConfig::unchecked("main")).await;
    queue.enqueue(diverged_push(&world)).await.unwrap();
    let done = processor.process_next().await.unwrap().unwrap();
    assert_eq!(done.status, MergeStatus::Merged, "{:?}", done.detail);
    let who = git(&world.origin, &["log", "-1", "--format=%an|%B", "main"]);
    assert!(who.starts_with("aura merge queue|"), "{who}");
    assert!(!who.contains("Co-authored-by"), "{who}");
}
