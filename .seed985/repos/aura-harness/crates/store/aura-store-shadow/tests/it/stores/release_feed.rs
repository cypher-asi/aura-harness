//! The release feed against a real local store and a throwaway Postgres:
//! the first copy, a re-run that writes nothing, a reclassified record,
//! verification and its sealed columns.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::release_feed::{
    Classification, Reclassify, ReleaseFeedStore, ReleaseKind, ReleaseRecord,
};
use aura_store_db::RocksStore;
use aura_store_shadow::stores::release_feed::{ReleaseFeed, RELEASE_FEED};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::sync::Arc;

/// A backfilled record whose title no column but the sealed body may
/// hold.
fn record(sha: &str, landed_ms: u64) -> ReleaseRecord {
    ReleaseRecord {
        merge_commit: sha.to_string(),
        landed_ms,
        repo: "github.com/cypher-asi/aura-harness".to_string(),
        target: "main".to_string(),
        kind: ReleaseKind::Fix,
        title: format!("marker-{sha}: the queue stops retrying"),
        summary: "What changed.".to_string(),
        area: "merge queue".to_string(),
        pr: Some(727),
        branch: Some(format!("aura/{sha}-rus1")),
        author: Some("RUS1".to_string()),
        entry: Some("q1".to_string()),
        classified: Classification::Fallback {
            reason: "backfill".to_string(),
        },
        reclassify: Some(Reclassify {
            attempts: 0,
            due_ms: landed_ms + 60_000,
        }),
    }
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let feed: Arc<dyn Domain> = Arc::new(ReleaseFeed::new(Arc::clone(store)));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![feed])
}

/// `writer`'s copied release feed rows.
async fn copied(db: &TestDb, writer: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind = $2")
        .bind(writer)
        .bind(RELEASE_FEED.code())
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_first_copy_sends_every_record_once_and_a_rerun_writes_nothing() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let feed = ReleaseFeedStore::for_store(&store);
    for (sha, landed_ms) in [("abcd01", 10), ("abcd02", 20), ("abcd03", 30)] {
        feed.insert_new(&record(sha, landed_ms)).unwrap();
    }
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (first.domain, first.rows, first.sent),
        ("release-feed", 3, 3)
    );
    assert_eq!(copied(&db, writer).await, 3);

    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "a re-run sends nothing"
    );
    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(
        (repaired.sent, repaired.deleted),
        (0, 0),
        "a full pass finds nothing to send"
    );
    assert_eq!(copied(&db, writer).await, 3, "no duplicates");

    let landed_again = feed.insert_new(&record("abcd01", 10)).unwrap();
    assert!(!landed_again, "a commit is stored once");
    let still = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((still.rows, still.sent), (3, 0));
    db.close().await;
}

#[tokio::test]
async fn a_reclassified_record_replaces_its_row() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let feed = ReleaseFeedStore::for_store(&store);
    let fallback = record("abcd01", 10);
    feed.insert_new(&fallback).unwrap();
    feed.insert_new(&record("abcd02", 20)).unwrap();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let mut answered = fallback;
    answered.kind = ReleaseKind::Feature;
    answered.classified = Classification::Llm {
        model: "haiku".to_string(),
        at_ms: 40,
    };
    answered.reclassify = None;
    feed.upsert(&answered).unwrap();
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (2, 1, 0));
    assert_eq!(copied(&db, writer).await, 2);

    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!(check.domain, "release-feed");
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 2));
    db.close().await;
}

#[tokio::test]
async fn bodies_leave_sealed_and_only_records_are_copied() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let feed = ReleaseFeedStore::for_store(&store);
    feed.insert_new(&record("abcd01", 10)).unwrap();
    feed.insert_new(&record("abcd02", 20)).unwrap();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let stored: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT row_key, digest, body FROM keyed_rows WHERE writer_id = $1 ORDER BY row_key",
    )
    .bind(writer)
    .fetch_all(&db.admin)
    .await
    .unwrap();
    let keys: Vec<&[u8]> = stored.iter().map(|(key, _, _)| key.as_slice()).collect();
    assert_eq!(keys, [&b"c/abcd01"[..], b"c/abcd02"], "no index rows");
    let local = ReleaseFeed::new(Arc::clone(&store)).rows().unwrap();
    let cipher = store.cipher().unwrap();
    for ((_, digest, body), row) in stored.iter().zip(&local) {
        assert_eq!(digest.as_slice(), cipher.digest(&row.plain).as_slice());
        assert_eq!(cipher.open(body).unwrap(), row.plain);
        let shows = |needle: &[u8]| body.windows(needle.len()).any(|w| w == needle);
        assert!(!shows(b"marker-"), "a body says what it holds");
    }
    db.close().await;
}
