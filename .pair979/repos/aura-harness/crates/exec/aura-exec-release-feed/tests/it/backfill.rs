//! The backfill: the target's history becomes fallback records due now,
//! from queue merges, GitHub merges and direct commits, without merges
//! of the target into itself and without asking a model; once only.

use crate::support::*;
use aura_core_types::time::now_ms;
use aura_exec_release_feed::follow::{catch_up, history};
use aura_exec_release_feed::ReleaseKind;
use aura_store_db::release_feed::{Classification, ReleaseFeedQuery};

#[tokio::test]
async fn history_becomes_fallback_records_once_and_without_a_model() {
    let repo = Repo::new();
    let queued = repo.land_queued("aura/fix-scroll-rus12", "q1237", Some(FIX_FRAGMENT));
    let pull = repo.land(
        "aura/docs-guide-rus5",
        "Write the guide",
        &[("docs/guide.md", "# Guide\n")],
        "Merge pull request #163 from cypher-asi/aura/docs-guide-rus5",
    );
    repo.land(
        "side",
        "Side work",
        &[("side.txt", "x\n")],
        "Merge branch 'main' of https://github.com/cypher-asi/aura-harness",
    );
    repo.write("src/lib.rs", "pub fn y() {}\n");
    let direct = repo.commit("fix: stop the loop stall");
    let fixture = fixture(&repo, StubModel::new(vec![Reply::Fail]), quick());

    let found: Vec<String> = history(&fixture.feed, 100)
        .await
        .into_iter()
        .map(|landing| landing.commit)
        .collect();
    assert_eq!(found.len(), 4, "the sync merge is no landing: {found:?}");
    assert_eq!(catch_up(&fixture.feed, 100).await, 4);
    assert_eq!(catch_up(&fixture.feed, 100).await, 0, "once only");
    assert_eq!(fixture.model.calls(), 0);

    let page = fixture.store.page(&ReleaseFeedQuery::default()).unwrap();
    let commits: Vec<&str> = page
        .records
        .iter()
        .map(|r| r.merge_commit.as_str())
        .collect();
    assert_eq!(commits.len(), 4);
    assert!(commits.contains(&direct.as_str()));
    for record in &page.records {
        assert_eq!(
            record.classified,
            Classification::Fallback {
                reason: "backfill".to_string()
            }
        );
        let retry = record.reclassify.expect("due for a model");
        assert_eq!(retry.attempts, 0);
        assert!(retry.due_ms <= now_ms());
    }
    check_landings(&fixture, &queued, &pull, &direct);
}

/// What the backfilled records of a queue merge, a GitHub merge and a
/// direct commit say.
fn check_landings(fixture: &Fixture, queued: &str, pull: &str, direct: &str) {
    let get = |sha: &str| fixture.store.get(sha).unwrap().unwrap();
    let queued = get(queued);
    assert_eq!(queued.title, "Scroll keeps its place");
    assert_eq!(queued.kind, ReleaseKind::Fix);
    assert_eq!(queued.entry.as_deref(), Some("q1237"));
    assert_eq!(queued.author.as_deref(), Some("RUS12"));
    let pull = get(pull);
    assert_eq!(pull.pr, Some(163));
    assert_eq!(pull.title, "Write the guide");
    assert_eq!(pull.kind, ReleaseKind::Docs);
    let direct = get(direct);
    assert_eq!(direct.kind, ReleaseKind::Fix);
    assert_eq!(direct.branch, None);
}

#[tokio::test]
async fn backfilled_records_are_classified_by_the_worker_pass() {
    let repo = Repo::new();
    repo.land_queued("aura/schedules-rus13", "q8", None);
    let fixture = fixture(
        &repo,
        StubModel::new(vec![Reply::Text(FEATURE_REPLY.into())]),
        quick(),
    );
    assert_eq!(catch_up(&fixture.feed, 10).await, 2);
    assert_eq!(fixture.feed.retry_due(now_ms()).await, 2);
    let page = fixture.store.page(&ReleaseFeedQuery::default()).unwrap();
    assert!(page.records.iter().all(|record| record.is_classified()));
    assert_eq!(fixture.model.calls(), 2);
}

#[tokio::test]
async fn the_queue_history_gives_backfilled_merges_their_pr_and_a_rerun_changes_nothing() {
    use aura_exec_merge_queue::MergeStatus;
    let repo = Repo::new();
    let branch = "aura/fix-scroll-rus12";
    let merged = repo.land_queued(branch, "q1237", Some(FIX_FRAGMENT));
    let mut fixture = fixture(&repo, StubModel::new(vec![Reply::Fail]), quick());

    // Backfilled before the queue's history was read: no PR.
    assert_eq!(catch_up(&fixture.feed, 10).await, 2);
    assert_eq!(fixture.store.get(&merged).unwrap().unwrap().pr, None);
    while fixture.changes.try_recv().is_ok() {}

    let history = [entry("q1237", branch, MergeStatus::Merged, &merged)];
    assert_eq!(fixture.feed.learn(&history), 1);
    assert_eq!(catch_up(&fixture.feed, 10).await, 0, "nothing new");
    let repaired = fixture.store.get(&merged).unwrap().unwrap();
    assert_eq!(repaired.pr, Some(812));
    assert_eq!(fixture.next_change().await, repaired, "the UI is told");
    assert_eq!(repaired.title, "Scroll keeps its place");

    let before = fixture.store.page(&ReleaseFeedQuery::default()).unwrap();
    assert_eq!(catch_up(&fixture.feed, 10).await, 0);
    assert_eq!(
        fixture.store.page(&ReleaseFeedQuery::default()).unwrap(),
        before
    );
    assert!(
        fixture.changes.try_recv().is_err(),
        "a rerun writes nothing"
    );
    assert_eq!(fixture.store.len().unwrap(), 2);
    assert_eq!(fixture.model.calls(), 0);
}
