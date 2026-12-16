//! One record per merge commit: a second landing of a commit asks no
//! model, a fallback is upgraded in place when the model answers later,
//! and a record that keeps failing is kept as it is after the last try.

use crate::support::*;
use aura_core_types::time::now_ms;
use aura_exec_merge_queue::MergeStatus;
use aura_exec_release_feed::feed::MAX_ATTEMPTS;
use aura_exec_release_feed::{Landing, ReleaseKind};
use aura_store_db::release_feed::{Classification, Reclassify, ReleaseFeedQuery};

const HOUR_MS: u64 = 3_600_000;

fn landing_of(commit: &str, branch: &str) -> Landing {
    Landing::from_entry(&entry("q7", branch, MergeStatus::Merged, commit)).unwrap()
}

#[tokio::test]
async fn a_commit_landed_twice_is_stored_and_asked_about_once() {
    let repo = Repo::new();
    let merged = repo.land_queued("aura/x-rus1", "q7", None);
    let fixture = fixture(
        &repo,
        StubModel::new(vec![Reply::Text(FEATURE_REPLY.into())]),
        quick(),
    );
    let landing = landing_of(&merged, "aura/x-rus1");
    let (first, second) = tokio::join!(
        fixture.feed.record_landing(&landing),
        fixture.feed.record_landing(&landing)
    );
    assert!(first.is_some() != second.is_some(), "exactly one stores it");
    assert!(fixture.feed.record_landing(&landing).await.is_none());
    assert_eq!(fixture.feed.insert_fallbacks(&[landing]).await, 0);
    assert_eq!(fixture.model.calls(), 1);
    assert_eq!(fixture.store.len().unwrap(), 1);
    assert!(fixture.store.get(&merged).unwrap().unwrap().is_classified());
}

#[tokio::test]
async fn a_fallback_is_upgraded_in_place_once_it_is_due_and_the_model_answers() {
    let repo = Repo::new();
    let merged = repo.land_queued("aura/fix-scroll-rus12", "q7", Some(FIX_FRAGMENT));
    let replies = vec![Reply::Fail, Reply::Text(FEATURE_REPLY.into())];
    let mut fixture = fixture(&repo, StubModel::new(replies), quick());
    let landing = landing_of(&merged, "aura/fix-scroll-rus12");
    fixture.feed.record_landing(&landing).await.unwrap();
    assert_eq!(fixture.next_change().await.kind, ReleaseKind::Fix);

    assert_eq!(fixture.feed.retry_due(now_ms()).await, 0, "not due yet");
    assert_eq!(fixture.model.calls(), 1);
    assert_eq!(fixture.feed.retry_due(now_ms() + HOUR_MS).await, 1);
    assert_eq!(fixture.model.calls(), 2);

    let upgraded = fixture.store.get(&merged).unwrap().unwrap();
    assert_eq!(fixture.next_change().await, upgraded);
    assert!(upgraded.is_classified());
    assert_eq!(upgraded.reclassify, None);
    assert_eq!(upgraded.kind, ReleaseKind::Feature);
    assert_eq!(upgraded.entry.as_deref(), Some("q7"));
    assert_eq!(upgraded.author.as_deref(), Some("RUS12"));
    let fixes = ReleaseFeedQuery::newest(Some(ReleaseKind::Fix));
    assert!(fixture.store.page(&fixes).unwrap().records.is_empty());
    assert_eq!(
        fixture.feed.retry_due(u64::MAX).await,
        0,
        "never asked again"
    );
    assert_eq!(fixture.model.calls(), 2);
}

#[tokio::test]
async fn a_failed_retry_is_due_later_and_the_last_one_keeps_the_fallback() {
    let repo = Repo::new();
    let merged = repo.land_queued("aura/fix-scroll-rus12", "q7", Some(FIX_FRAGMENT));
    let fixture = fixture(&repo, StubModel::new(vec![Reply::Fail]), quick());
    fixture
        .feed
        .record_landing(&landing_of(&merged, "aura/fix-scroll-rus12"))
        .await
        .unwrap();
    fixture.feed.retry_due(now_ms() + HOUR_MS).await;
    let again = fixture.store.get(&merged).unwrap().unwrap();
    let retry = again.reclassify.expect("due again");
    assert_eq!(retry.attempts, 2);
    assert!(retry.due_ms >= now_ms() + HOUR_MS / 2);

    let mut last = again;
    last.reclassify = Some(Reclassify {
        attempts: MAX_ATTEMPTS - 1,
        due_ms: 0,
    });
    fixture.store.upsert(&last).unwrap();
    assert_eq!(fixture.feed.retry_due(now_ms()).await, 0);
    let kept = fixture.store.get(&merged).unwrap().unwrap();
    assert_eq!(kept.reclassify, None, "final after the last attempt");
    assert!(matches!(kept.classified, Classification::Fallback { .. }));
    assert_eq!(kept.title, "Scroll keeps its place");
    assert_eq!(fixture.model.calls(), 3);
    assert!(fixture.store.due(u64::MAX, 10).unwrap().is_empty());
}

#[tokio::test]
async fn records_of_another_repo_are_left_to_its_own_feed() {
    let repo = Repo::new();
    let merged = repo.land_queued("aura/x-rus1", "q7", None);
    let fixture = fixture(&repo, StubModel::new(vec![Reply::Fail]), quick());
    let mut other = fixture
        .feed
        .record_landing(&landing_of(&merged, "aura/x-rus1"))
        .await
        .unwrap();
    other.repo = "another-repo".to_string();
    fixture.store.upsert(&other).unwrap();
    assert_eq!(fixture.feed.retry_due(u64::MAX).await, 0);
    assert_eq!(fixture.model.calls(), 1);
}
