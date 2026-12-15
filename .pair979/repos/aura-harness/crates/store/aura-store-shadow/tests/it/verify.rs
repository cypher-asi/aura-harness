//! `verify_all` against a real local store and a throwaway Postgres: a
//! clean copy, a copy behind, a diverged history, and an agent only
//! Postgres has.

use crate::pg::TestDb;
use crate::sync::{commit, commit_saying, local};
use aura_core_types::AgentId;
use aura_db::ensure_personal_org;
use aura_store_db::{ReadStore, WriteStore};
use aura_store_shadow::{Finding, ShadowSync};
use std::sync::Arc;

#[tokio::test]
async fn a_synced_store_verifies_clean_and_new_entries_show_as_behind() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (a, b) = (AgentId::new([1; 32]), AgentId::new([2; 32]));
    commit(&store, a, 7);
    commit(&store, b, 2);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant).unwrap();
    for report in sync.sync_all().await {
        report.unwrap();
    }

    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    assert_eq!(report.checked.len(), 2);
    assert!(report.checked.iter().all(|c| c.finding() == Finding::Match));

    commit(&store, a, 3);
    let report = sync.verify_all().await;
    assert!(report.is_clean(), "behind is not a mismatch: {report:?}");
    let behind = report.checked.iter().find(|c| c.agent == a).unwrap();
    assert_eq!(behind.finding(), Finding::Behind);
    assert_eq!((behind.local_head, behind.remote_head), (10, 7));
    db.close().await;
}

#[tokio::test]
async fn a_diverged_history_and_an_agent_only_in_postgres_are_reported() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let (shared, gone) = (AgentId::new([3; 32]), AgentId::new([4; 32]));
    let (_one, first) = local();
    commit(&first, shared, 4);
    commit(&first, gone, 2);
    let sync = ShadowSync::new(Arc::clone(&first), db.app.clone(), tenant).unwrap();
    for report in sync.sync_all().await {
        report.unwrap();
    }

    // Another store: the same first two entries, then a different
    // history, for one agent; none for the other.
    let (_two, other) = local();
    for entry in first.scan_record(shared, 1, 2).unwrap() {
        other
            .append_entry_direct(shared, entry.seq, &entry)
            .unwrap();
    }
    commit_saying(&other, shared, 2, "another prompt");
    let sync = ShadowSync::new(Arc::clone(&other), db.app.clone(), tenant).unwrap();
    let report = sync.verify_all().await;
    assert!(!report.is_clean());
    assert_eq!(report.checked.len(), 1);
    assert_eq!(report.checked[0].finding(), Finding::Mismatch(3));
    assert_eq!(report.checked[0].matching, 2);
    assert_eq!(report.only_in_postgres, [(gone, 2)]);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    db.close().await;
}

#[tokio::test]
async fn verify_writes_nothing_to_postgres() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    commit(&store, AgentId::new([5; 32]), 3);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant).unwrap();
    let report = sync.verify_all().await;
    assert_eq!(report.checked[0].finding(), Finding::Behind);
    let heads: i64 = sqlx::query_scalar("SELECT count(*) FROM agent_heads")
        .fetch_one(&db.admin)
        .await
        .unwrap();
    assert_eq!(heads, 0, "no head made, no lease taken");
    db.close().await;
}
