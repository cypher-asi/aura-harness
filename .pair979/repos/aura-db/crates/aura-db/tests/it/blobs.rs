//! Blob chunks against a real Postgres: put, list, read back, replace and
//! delete per writer and table, refused hashes, and row-level security.

use crate::support::TestDb;
use aura_db::{
    blob_chunk_body, blob_chunk_ids, delete_blobs, ensure_personal_org, put_blob_chunk, BlobChunk,
    BlobChunkId, DbError, Table, Tenant, TenantTx, Uuid,
};

const SESSIONS: Table = Table::new(20, "sessions");
const CHAT_NOTES: Table = Table::new(21, "chat_notes");

fn chunk(hash: u8, index: u32, body: &str) -> BlobChunk {
    BlobChunk {
        hash: vec![hash; 32],
        chunk: index,
        digest: vec![u8::try_from(index).unwrap(); 32],
        body: body.as_bytes().to_vec(),
    }
}

fn id(hash: u8, index: u32) -> BlobChunkId {
    BlobChunkId {
        hash: vec![hash; 32],
        chunk: index,
        digest: vec![u8::try_from(index).unwrap(); 32],
    }
}

async fn put(db: &TestDb, tenant: Tenant, writer: Uuid, table: Table, chunks: &[BlobChunk]) {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    for chunk in chunks {
        put_blob_chunk(&mut tx, writer, table, chunk).await.unwrap();
    }
    tx.commit().await.unwrap();
}

async fn ids(db: &TestDb, tenant: Tenant, writer: Uuid, table: Table) -> Vec<BlobChunkId> {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    blob_chunk_ids(&mut tx, writer, table).await.unwrap()
}

async fn body(db: &TestDb, tenant: Tenant, writer: Uuid, hash: u8, index: u32) -> Option<Vec<u8>> {
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    blob_chunk_body(&mut tx, writer, SESSIONS, &[hash; 32], index)
        .await
        .unwrap()
}

#[tokio::test]
async fn chunks_are_put_read_replaced_and_deleted_per_writer_and_table() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let (one, two) = (Uuid::now_v7(), Uuid::now_v7());
    let sessions = SESSIONS;
    put(
        &db,
        tenant,
        one,
        sessions,
        &[chunk(2, 1, "b1"), chunk(2, 0, "b0")],
    )
    .await;
    put(&db, tenant, one, sessions, &[chunk(1, 0, "a0")]).await;
    put(&db, tenant, two, sessions, &[chunk(1, 0, "theirs")]).await;
    put(&db, tenant, one, CHAT_NOTES, &[chunk(1, 0, "notes")]).await;

    assert_eq!(
        ids(&db, tenant, one, sessions).await,
        [id(1, 0), id(2, 0), id(2, 1)]
    );
    assert_eq!(body(&db, tenant, one, 2, 1).await.unwrap(), b"b1");
    assert_eq!(body(&db, tenant, one, 2, 9).await, None);

    put(&db, tenant, one, sessions, &[chunk(2, 1, "repaired")]).await;
    assert_eq!(body(&db, tenant, one, 2, 1).await.unwrap(), b"repaired");

    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    delete_blobs(&mut tx, one, sessions, &[vec![2; 32]])
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(ids(&db, tenant, one, sessions).await, [id(1, 0)]);
    assert_eq!(
        ids(&db, tenant, two, sessions).await,
        [id(1, 0)],
        "another writer's stay"
    );
    assert_eq!(
        ids(&db, tenant, one, CHAT_NOTES).await,
        [id(1, 0)],
        "another table's stay"
    );
    db.close().await;
}

#[tokio::test]
async fn a_short_hash_is_refused_and_nothing_lands() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let writer = Uuid::now_v7();
    let mut bad = chunk(1, 0, "x");
    bad.hash.pop();
    let mut tx = TenantTx::begin(&db.app, tenant).await.unwrap();
    let err = put_blob_chunk(&mut tx, writer, SESSIONS, &bad)
        .await
        .unwrap_err();
    assert!(matches!(err, DbError::InvalidBatch { .. }), "{err:?}");
    drop(tx);
    assert!(ids(&db, tenant, writer, SESSIONS).await.is_empty());
    db.close().await;
}

#[tokio::test]
async fn one_org_sees_none_of_another_orgs_blobs() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let alice = ensure_personal_org(&db.app, "zos-alice").await.unwrap();
    let bob = ensure_personal_org(&db.app, "zos-bob").await.unwrap();
    let writer = Uuid::now_v7();
    put(&db, alice, writer, SESSIONS, &[chunk(1, 0, "a")]).await;
    assert!(ids(&db, bob, writer, SESSIONS).await.is_empty());
    assert_eq!(body(&db, bob, writer, 1, 0).await, None);

    // Not by name of a partition either, with no tenant set.
    let mut app = db.app.acquire().await.unwrap();
    let mut visible = 0_i64;
    for n in 0..16 {
        let sql = format!("SELECT count(*) FROM blobs_p{n:02}");
        let count: i64 = sqlx::query_scalar(&sql).fetch_one(&mut *app).await.unwrap();
        visible += count;
    }
    assert_eq!(visible, 0, "no tenant, no blobs");
    db.close().await;
}
