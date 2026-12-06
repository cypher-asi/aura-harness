//! The hook on the merge queue: a merged entry is classified and stored
//! with where it came from; anything else stores nothing.

use crate::support::*;
use aura_exec_merge_queue::{MergeStatus, QueueEvent};
use aura_exec_release_feed::{follow, ReleaseKind};
use aura_store_db::release_feed::{Classification, ReleaseFeedQuery};
use std::sync::Arc;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

#[tokio::test]
async fn a_merged_entry_is_classified_and_stored_with_its_pr_branch_and_author() {
    let repo = Repo::new();
    let branch = "aura/workflow-schedule-rus539";
    let merged = repo.land_queued(branch, "q1238", Some(FIX_FRAGMENT));
    let mut fixture = fixture(
        &repo,
        StubModel::new(vec![Reply::Text(FEATURE_REPLY.into())]),
        quick(),
    );
    let (events, receiver) = broadcast::channel(16);
    let quit = CancellationToken::new();
    tokio::spawn(follow(receiver, Arc::clone(&fixture.feed), quit.clone()));

    let failed = entry("q1237", "aura/broken-rus1", MergeStatus::Failed, &merged);
    events.send(QueueEvent::Finished(Box::new(failed))).unwrap();
    events.send(QueueEvent::Changed).unwrap();
    let landed = entry("q1238", branch, MergeStatus::Merged, &merged);
    events.send(QueueEvent::Finished(Box::new(landed))).unwrap();

    let told = fixture.next_change().await;
    let stored = fixture.store.get(&merged).unwrap().unwrap();
    assert_eq!(told, stored);
    assert_eq!(stored.kind, ReleaseKind::Feature);
    assert_eq!(stored.title, "Workflows run on a schedule");
    assert_eq!(stored.area, "workflows");
    assert_eq!(stored.pr, Some(812));
    assert_eq!(stored.branch.as_deref(), Some(branch));
    assert_eq!(stored.author.as_deref(), Some("RUS539"));
    assert_eq!(stored.entry.as_deref(), Some("q1238"));
    assert_eq!(
        (stored.repo.as_str(), stored.target.as_str()),
        ("test-repo", "main")
    );
    assert!(
        matches!(stored.classified, Classification::Llm { ref model, .. } if model == "stub-haiku")
    );
    assert_eq!(stored.reclassify, None);
    assert_eq!(
        fixture.store.len().unwrap(),
        1,
        "the failed entry stores nothing"
    );
    assert_eq!(fixture.model.calls(), 1);
    let page = fixture.store.page(&ReleaseFeedQuery::default()).unwrap();
    assert_eq!(page.records, [stored]);
    quit.cancel();
}

#[tokio::test]
async fn the_hook_stops_when_its_queue_goes() {
    let repo = Repo::new();
    let fixture = fixture(&repo, StubModel::new(Vec::new()), quick());
    let (events, receiver) = broadcast::channel::<QueueEvent>(4);
    let following = tokio::spawn(follow(receiver, fixture.feed, CancellationToken::new()));
    drop(events);
    tokio::time::timeout(std::time::Duration::from_secs(5), following)
        .await
        .expect("the hook ends")
        .unwrap();
}
