//! A model that fails, answers nonsense or never answers leaves a
//! fallback made from the changelog fragment, due for another try, and
//! the hook goes on with the next landing.

use crate::support::*;
use aura_exec_merge_queue::{MergeStatus, QueueEvent};
use aura_exec_release_feed::{follow, Landing, ReleaseKind};
use aura_store_db::release_feed::Classification;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

fn landing_of(commit: &str, branch: &str) -> Landing {
    let entry = entry("q7", branch, MergeStatus::Merged, commit);
    Landing::from_entry(&entry).unwrap()
}

#[tokio::test]
async fn each_failure_of_the_model_stores_a_fallback_from_the_fragment() {
    let cases = [
        (Reply::Fail, "model failed"),
        (
            Reply::Text("Sure! It is a fix.".into()),
            "invalid answer: no JSON object",
        ),
        (Reply::Hang, "model timed out"),
    ];
    for (reply, reason) in cases {
        let repo = Repo::new();
        let branch = "aura/fix-scroll-rus12";
        let merged = repo.land_queued(branch, "q7", Some(FIX_FRAGMENT));
        let fixture = fixture(&repo, StubModel::new(vec![reply]), quick());
        let started = Instant::now();
        let stored = fixture
            .feed
            .record_landing(&landing_of(&merged, branch))
            .await
            .expect("a fallback is stored");
        assert!(started.elapsed() < Duration::from_secs(10), "{reason}");
        assert_eq!(stored.title, "Scroll keeps its place", "{reason}");
        assert_eq!(stored.kind, ReleaseKind::Fix, "{reason}");
        assert_eq!(
            stored.summary, "The chat no longer jumps to the top. Even on resize.",
            "{reason}"
        );
        assert_eq!(
            stored.classified,
            Classification::Fallback {
                reason: reason.to_string()
            }
        );
        let retry = stored.reclassify.expect("due for another try");
        assert_eq!(retry.attempts, 1);
        assert_eq!(fixture.store.get(&merged).unwrap(), Some(stored));
    }
}

#[tokio::test]
async fn the_hook_goes_on_after_a_failed_model() {
    let repo = Repo::new();
    let first = repo.land_queued("aura/fix-scroll-rus12", "q7", Some(FIX_FRAGMENT));
    let second = repo.land_queued("aura/schedules-rus13", "q8", None);
    let replies = vec![Reply::Fail, Reply::Text(FEATURE_REPLY.into())];
    let mut fixture = fixture(&repo, StubModel::new(replies), quick());
    let (events, receiver) = broadcast::channel(16);
    let quit = CancellationToken::new();
    tokio::spawn(follow(receiver, Arc::clone(&fixture.feed), quit.clone()));

    let merged = |id, branch, commit| {
        QueueEvent::Finished(Box::new(entry(id, branch, MergeStatus::Merged, commit)))
    };
    events
        .send(merged("q7", "aura/fix-scroll-rus12", &first))
        .unwrap();
    let fallback = fixture.next_change().await;
    assert!(!fallback.is_classified());
    events
        .send(merged("q8", "aura/schedules-rus13", &second))
        .unwrap();
    let classified = fixture.next_change().await;
    assert_eq!(classified.merge_commit, second);
    assert!(classified.is_classified());
    assert_eq!(fixture.store.len().unwrap(), 2);
    quit.cancel();
}

#[tokio::test]
async fn a_landing_git_cannot_read_still_gets_a_record() {
    let repo = Repo::new();
    let fixture = fixture(&repo, StubModel::new(vec![Reply::Fail]), quick());
    let missing = "0123456789abcdef0123456789abcdef01234567";
    let stored = fixture
        .feed
        .record_landing(&landing_of(missing, "aura/ghost-rus9"))
        .await
        .expect("a fallback");
    assert_eq!(stored.title, "Merge aura/ghost-rus9 (q7)");
    assert_eq!(stored.author.as_deref(), Some("RUS9"));
}
