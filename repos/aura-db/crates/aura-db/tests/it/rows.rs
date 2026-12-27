//! Keyed rows against a real Postgres: put, replace and delete per
//! writer, digests, row-level security, and the partitions' policy.

use crate::support::TestDb;
use aura_db::{
    delete_keyed, ensure_personal_org, keyed_digests, keyed_rows, lock_keyed, put_keyed, DbError,
    KeyedRow, Table, Tenant, TenantTx, Uuid,
};
use sqlx::Executor as _;

const AGENTS: Table = Table::new(1, "agents");
const PROJECTS: Table = Table::new(2, "projects");

fn row(key: &str, version: u8) -> KeyedRow {
    KeyedRow {
        key: key.as_bytes().to_vec(),
        digest: vec![version; 32],
        body: format!("sealed {key} v{version}").into_bytes(),
    }
}

async fn put(db: &TestDb, tenant: Tenant, writer: Uuid, rows: &[KeyedRow]) {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    put_keyed(&mut tx, writer, AGENTS, rows).await.unwrap();
    tx.commit().await.unwrap();
}

async fn read(db: &TestDb, tenant: Tenant, writer: Uuid, table: Table) -> Vec<KeyedRow> {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    keyed_rows(&mut tx, writer, table).await.unwrap()
}

#[tokio::test]
async fn rows_are_put_replaced_and_deleted_per_writer_and_table() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
    put(&db, tenant, one, &[row("b", 1), row("a", 1)]).await;
    put(&db, tenant, two, &[row("a", 9)]).await;
    put(&db, tenant, one, &[row("a", 2)]).await;

    assert_eq!(
        read(&db, tenant, one, AGENTS).await,
        [row("a", 2), row("b", 1)]
    );
    assert_eq!(read(&db, tenant, two, AGENTS).await, [row("a", 9)]);
    assert!(read(&db, tenant, one, PROJECTS).await.is_empty());

    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    assert_eq!(
        lock_keyed(&mut tx, one, AGENTS, b"a").await.unwrap(),
        Some(row("a", 2).body)
    );
    assert!(lock_keyed(&mut tx, one, PROJECTS, b"a")
        .await
        .unwrap()
        .is_none());
    delete_keyed(&mut tx, one, AGENTS, &[b"a".to_vec()])
        .await
        .unwrap();
    let digests = keyed_digests(&mut tx, one, AGENTS).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(digests, [(b"b".to_vec(), vec![1; 32])]);
    assert_eq!(
        read(&db, tenant, two, AGENTS).await,
        [row("a", 9)],
        "another writer's stay"
    );
    db.close().await;
}

#[tokio::test]
async fn a_bad_digest_is_refused_and_nothing_lands() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let writer = Uuid::now_v7();
    let mut bad = row("x", 1);
    bad.digest.pop();
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    let err = put_keyed(&mut tx, writer, AGENTS, &[row("w", 1), bad])
        .await
        .unwrap_err();
    assert!(matches!(err, DbError::InvalidBatch { .. }), "{err:?}");
    drop(tx);
    assert!(read(&db, tenant, writer, AGENTS).await.is_empty());
    db.close().await;
}

#[tokio::test]
async fn one_org_sees_none_of_another_orgs_keyed_rows() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let alice = ensure_personal_org(&db.app, "zos-alice").await.unwrap();
    let bob = ensure_personal_org(&db.app, "zos-bob").await.unwrap();
    let writer = Uuid::now_v7();
    put(&db, alice, writer, &[row("a", 1)]).await;
    assert!(read(&db, bob, writer, AGENTS).await.is_empty());

    // Not by name of a partition either, nor without a tenant.
    let mut app = db.app.acquire().await.unwrap();
    let mut visible = 0_i64;
    for n in 0..16 {
        let sql = format!("SELECT count(*) FROM keyed_rows_p{n:02}");
        let count: i64 = sqlx::query_scalar(&sql).fetch_one(&mut *app).await.unwrap();
        visible += count;
    }
    assert_eq!(visible, 0, "no tenant, no rows");
    let forged = format!(
        "INSERT INTO keyed_rows (org_id, user_id, writer_id, kind, row_key, digest, body) \
         VALUES ('{}', '{}', '{writer}', 1, 'k', decode(repeat('00', 32), 'hex'), 'b')",
        alice.org_id, alice.user_id
    );
    assert!(
        app.execute(forged.as_str()).await.is_err(),
        "the policy refuses it"
    );
    db.close().await;
}
