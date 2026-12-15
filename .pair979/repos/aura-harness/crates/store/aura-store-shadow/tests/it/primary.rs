//! Primary mode's sync against a real local store and a throwaway
//! Postgres: the verify gate, read-only agents, the offline buffer.

use crate::pg::TestDb;
use crate::sync::{commit, commit_saying, local};
use aura_core_types::AgentId;
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::{ReadStore, StoreError, WriteGate, WriteStore};
use aura_store_shadow::{ReadOnly, ShadowError, ShadowSync, SyncStatus, PRIMARY_LEASE};
use sqlx::postgres::PgPoolOptions;
use std::sync::Arc;

/// Append one more entry to `agent` the way the kernel does.
fn kernel_append(store: &aura_store_db::RocksStore, agent: AgentId) -> Result<(), StoreError> {
    let head = store.get_head_seq(agent)?;
    let prev = (head > 0).then(|| store.get_record_entry(agent, head).unwrap().tx.hash);
    let tx = aura_core_types::Transaction::new_chained(
        agent,
        aura_core_types::TransactionType::UserPrompt,
        format!("prompt {}", head + 1).into_bytes(),
        prev.as_ref(),
    );
    let entry = aura_core_types::RecordEntry::builder(head + 1, tx).build();
    store.append_entry_direct(agent, head + 1, &entry)
}

#[tokio::test]
async fn a_clean_store_passes_the_check_and_has_nothing_pending() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([1; 32]);
    commit(&store, agent, 7);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let status = SyncStatus::default();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_lease(PRIMARY_LEASE)
        .primary(status.clone());
    sync.primary_check().await.unwrap();
    for report in sync.primary_pass(&status).await {
        report.unwrap();
    }
    assert_eq!(status.is_online(), Some(true));
    assert_eq!((status.pending(), status.line()), (0, None));
    assert_eq!(status.read_only(agent), None);
    assert!(sync.primary_check().await.unwrap().is_clean());
    db.close().await;
}

#[tokio::test]
async fn a_mismatch_fails_the_check() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentId::new([2; 32]);
    let (_one, first) = local();
    commit(&first, agent, 3);
    let sync = ShadowSync::new(Arc::clone(&first), db.app.clone(), tenant).unwrap();
    sync.sync_agent(agent).await.unwrap();

    let (_two, other) = local();
    commit_saying(&other, agent, 3, "another prompt");
    let sync = ShadowSync::new(Arc::clone(&other), db.app.clone(), tenant).unwrap();
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("1 agent(s) disagree"), "{why}");
    db.close().await;
}

#[tokio::test]
async fn another_writers_lease_makes_the_agent_read_only_and_refuses_the_kernel() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentId::new([3; 32]);
    let (_dir, store) = local();
    commit(&store, agent, 2);
    let elsewhere = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant).unwrap();
    elsewhere.sync_agent(agent).await.unwrap();

    let status = SyncStatus::default();
    store.set_write_gate(Arc::new(status.clone())).unwrap();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .primary(status.clone());
    let reports = sync.primary_pass(&status).await;
    assert!(
        matches!(
            reports[..],
            [Err(ShadowError::Db(aura_db::DbError::NotWriter { .. }))]
        ),
        "{reports:?}"
    );
    assert_eq!(status.read_only(agent), Some(ReadOnly::HeldElsewhere));
    assert_eq!(
        status.is_online(),
        Some(true),
        "a held lease isn't an outage"
    );
    let err = kernel_append(&store, agent).unwrap_err();
    assert!(matches!(err, StoreError::ReadOnly { .. }), "{err:?}");
    assert!(store.turn_refusal(agent).is_some());
    assert_eq!(store.get_head_seq(agent).unwrap(), 2);

    // Once the other writer gives it back, the next pass frees it.
    sqlx::query("UPDATE agent_heads SET writer_id = NULL")
        .execute(&db.admin)
        .await
        .unwrap();
    for report in sync.primary_pass(&status).await {
        report.unwrap();
    }
    assert_eq!(status.read_only(agent), None);
    kernel_append(&store, agent).unwrap();
    db.close().await;
}

#[tokio::test]
async fn an_agent_only_postgres_has_is_read_only() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let (theirs, ours) = (AgentId::new([4; 32]), AgentId::new([5; 32]));
    let (_one, other) = local();
    commit(&other, theirs, 4);
    ShadowSync::new(Arc::clone(&other), db.app.clone(), tenant)
        .unwrap()
        .sync_agent(theirs)
        .await
        .unwrap();

    let (_two, store) = local();
    commit(&store, ours, 1);
    let status = SyncStatus::default();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .primary(status.clone());
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("1 agent(s) are only in Postgres"), "{why}");
    for report in sync.primary_pass(&status).await {
        report.unwrap();
    }
    assert_eq!(
        status.read_only(theirs),
        Some(ReadOnly::OnlyInPostgres { remote: 4 })
    );
    assert_eq!(status.read_only(ours), None);
    db.close().await;
}

/// A sync like `live` whose pool is closed: a database that doesn't answer.
async fn dead_twin(
    db: &TestDb,
    store: &Arc<aura_store_db::RocksStore>,
    tenant: aura_db::Tenant,
    writer: Uuid,
    status: &SyncStatus,
) -> ShadowSync {
    let dead_pool = PgPoolOptions::new()
        .connect_with(db.app_options.clone())
        .await
        .unwrap();
    dead_pool.close().await;
    ShadowSync::new(Arc::clone(store), dead_pool, tenant)
        .unwrap()
        .with_writer(writer)
        .primary(status.clone())
}

#[tokio::test]
async fn a_dead_database_counts_as_offline_and_buffers_up_to_the_cap() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentId::new([6; 32]);
    let (_dir, store) = local();
    commit(&store, agent, 2);
    let status = SyncStatus::with_cap(3);
    store.set_write_gate(Arc::new(status.clone())).unwrap();
    let writer = Uuid::now_v7();
    let live = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .primary(status.clone());
    for report in live.primary_pass(&status).await {
        report.unwrap();
    }

    let dead = dead_twin(&db, &store, tenant, writer, &status).await;
    kernel_append(&store, agent).unwrap();
    kernel_append(&store, agent).unwrap();
    let reports = dead.primary_pass(&status).await;
    assert!(
        matches!(reports[..], [Err(ShadowError::Db(_))]),
        "{reports:?}"
    );
    assert_eq!(status.is_online(), Some(false));
    assert_eq!(status.pending(), 2);
    assert_eq!(
        status.line().as_deref(),
        Some("Database offline, 2 changes waiting to sync")
    );
    assert_eq!(store.turn_refusal(agent), None, "under the cap");
    assert_eq!(status.read_only(agent), None, "an outage isn't a refusal");

    // At the cap new turns stop, but commits of a running turn land.
    kernel_append(&store, agent).unwrap();
    dead.primary_pass(&status).await;
    assert_eq!(status.pending(), 3);
    assert!(store.turn_refusal(agent).is_some());
    assert!(status.refuse_append(agent).is_none());
    kernel_append(&store, agent).unwrap();

    // Back online, everything buffered is sent.
    for report in live.primary_pass(&status).await {
        assert_eq!(report.unwrap().sent, 4);
    }
    assert_eq!((status.is_online(), status.pending()), (Some(true), 0));
    assert_eq!(store.turn_refusal(agent), None);
    db.close().await;
}

#[tokio::test]
async fn a_restarted_sync_with_the_same_writer_takes_its_lease_back() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let agent = AgentId::new([7; 32]);
    let (_dir, store) = local();
    commit(&store, agent, 2);
    let writer = Uuid::now_v7();
    let before = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_lease(PRIMARY_LEASE);
    before.sync_agent(agent).await.unwrap();
    drop(before);

    commit(&store, agent, 1);
    let after = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_lease(PRIMARY_LEASE);
    assert_eq!(after.sync_agent(agent).await.unwrap().sent, 1);
    let stranger = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant).unwrap();
    assert!(matches!(
        stranger.sync_agent(agent).await,
        Err(ShadowError::Db(aura_db::DbError::NotWriter { .. }))
    ));
    db.close().await;
}
