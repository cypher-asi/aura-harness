//! [`PgReads`] against a throwaway Postgres: it serves what the local
//! store would, from Postgres below the checked head and locally above
//! it, and reads locally the moment a row is wrong.

use crate::pg::TestDb;
use crate::sync::{commit, local};
use aura_core_types::AgentId;
use aura_db::{ensure_personal_org, DbError, Tenant};
use aura_store_db::{ReadStore, RocksStore};
use aura_store_shadow::{CheckedHeads, PgReads, ShadowSync};
use sqlx::postgres::PgPoolOptions;
use std::sync::Arc;
use std::time::Duration;

/// `store` synced for `tenant` in read mode, and a reader of it,
/// connected.
async fn synced_reader(db: &TestDb, store: &Arc<RocksStore>, tenant: Tenant) -> PgReads {
    let checked = CheckedHeads::default();
    let sync = ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_checked(checked.clone());
    for report in sync.sync_all().await {
        report.unwrap();
    }
    let reads = PgReads::new(Arc::clone(store), checked).unwrap();
    let options = db.app_options.clone();
    let connect = move || async move {
        PgPoolOptions::new()
            .max_connections(4)
            .connect_with(options)
            .await
            .map_err(|e| DbError::Connect {
                target: "the test database".to_string(),
                why: e.to_string(),
            })
    };
    let outcome = reads.connect(tenant, connect).unwrap();
    let told = tokio::task::spawn_blocking(move || outcome.recv_timeout(Duration::from_secs(20)))
        .await
        .unwrap()
        .unwrap();
    told.unwrap();
    reads
}

/// `read` on a blocking thread, as the app's callers do.
async fn blocking<T: Send + 'static>(
    reads: &Arc<PgReads>,
    read: impl FnOnce(&PgReads) -> T + Send + 'static,
) -> T {
    let reads = Arc::clone(reads);
    tokio::task::spawn_blocking(move || read(&reads))
        .await
        .unwrap()
}

#[tokio::test]
async fn reads_from_postgres_equal_the_local_ones_and_the_tail_is_local() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([1; 32]);
    commit(&store, agent, 30);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let reads = Arc::new(synced_reader(&db, &store, tenant).await);
    assert_eq!(reads.checked().get(agent), Some(30));

    for (from, limit) in [(1, 30), (0, 5), (10, 7), (25, 100), (31, 5)] {
        let got = blocking(&reads, move |r| r.scan_record(agent, from, limit).unwrap()).await;
        assert_eq!(
            got,
            store.scan_record(agent, from, limit).unwrap(),
            "{from} {limit}"
        );
    }
    assert_eq!(
        reads.served_from_postgres(),
        4,
        "all but the scan past the head"
    );

    // New local entries, not synced: the scan's tail comes from local.
    commit(&store, agent, 5);
    let got = blocking(&reads, move |r| r.scan_record(agent, 20, 50).unwrap()).await;
    assert_eq!(got, store.scan_record(agent, 20, 50).unwrap());
    assert_eq!(got.last().map(|e| e.seq), Some(35));
    assert_eq!(reads.served_from_postgres(), 5);
    db.close().await;
}

#[tokio::test]
async fn a_tampered_row_reads_locally_and_drops_the_trust() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([2; 32]);
    commit(&store, agent, 4);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let reads = Arc::new(synced_reader(&db, &store, tenant).await);
    sqlx::query("UPDATE record_entries SET body = body || '\\x00'::bytea WHERE seq = 2")
        .execute(&db.admin)
        .await
        .unwrap();

    let got = blocking(&reads, move |r| r.scan_record(agent, 1, 10).unwrap()).await;
    assert_eq!(got, store.scan_record(agent, 1, 10).unwrap());
    assert_eq!(reads.served_from_postgres(), 0);
    assert_eq!(
        reads.checked().get(agent),
        None,
        "verified again before trusted again"
    );
    db.close().await;
}

#[tokio::test]
async fn a_reader_whose_database_is_gone_reads_locally() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([3; 32]);
    commit(&store, agent, 3);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let checked = CheckedHeads::default();
    let sync = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_checked(checked.clone());
    for report in sync.sync_all().await {
        report.unwrap();
    }
    let reads = Arc::new(PgReads::new(Arc::clone(&store), checked).unwrap());
    let outcome = reads
        .connect(tenant, || async {
            let unreachable = "postgres://nobody:none@127.0.0.1:1/none";
            PgPoolOptions::new()
                .acquire_timeout(Duration::from_secs(2))
                .connect(unreachable)
                .await
                .map_err(|e| DbError::Connect {
                    target: "nowhere".to_string(),
                    why: e.to_string(),
                })
        })
        .unwrap();
    let told = tokio::task::spawn_blocking(move || outcome.recv_timeout(Duration::from_secs(20)))
        .await
        .unwrap()
        .unwrap();
    assert!(told.is_err());
    let got = blocking(&reads, move |r| r.scan_record(agent, 1, 10).unwrap()).await;
    assert_eq!(got, store.scan_record(agent, 1, 10).unwrap());
    assert_eq!(reads.served_from_postgres(), 0);
    db.close().await;
}
