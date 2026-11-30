//! Gate's learning data against a real local store and a throwaway
//! Postgres: its first copy, a resumed one, verification and its sealed
//! columns.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::RocksStore;
use aura_store_shadow::stores::gate::{GateLearning, GATE_ATTEMPTS, GATE_REPLAY_CRITERIA};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;

const ATTEMPTS: &str = "gate/attempts.jsonl";
const CRITERIA: &str = "gate/replay_criteria.json";

/// An attempt line, long enough that its sealed body has a byte 30.
fn attempt(n: u32) -> String {
    format!("{{\"kind\":\"attempt\",\"prompt\":\"marker-{n} fix the failing build\"}}\n")
}

fn data_dir(store: &RocksStore) -> &Path {
    store.db_handle().path().parent().unwrap()
}

fn append(store: &RocksStore, lines: impl IntoIterator<Item = String>) {
    let path = data_dir(store).join(ATTEMPTS);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    for line in lines {
        file.write_all(line.as_bytes()).unwrap();
    }
}

fn write_criteria(store: &RocksStore, json: &str) {
    let path = data_dir(store).join(CRITERIA);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, json).unwrap();
}

const TWO_CRITERIA: &str =
    r#"{"w 1f": {"items": ["marker-c1 builds"]}, "w 2e": {"items": ["marker-c2 tests pass"]}}"#;

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let gate: Arc<dyn Domain> = Arc::new(GateLearning::of_store(store));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![gate])
}

async fn gate_rows(db: &TestDb, writer: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind IN ($2, $3)")
        .bind(writer)
        .bind(GATE_ATTEMPTS.code())
        .bind(GATE_REPLAY_CRITERIA.code())
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_first_copy_sends_every_row_once_then_only_new_lines() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    append(&store, (0..3).map(attempt));
    write_criteria(&store, TWO_CRITERIA);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.rows, first.sent), ("gate", 5, 5));
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing new, nothing sent"
    );

    append(&store, [attempt(3), attempt(4), "{\"partial\"".to_string()]);
    let more = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((more.rows, more.sent), (7, 2), "the partial line waits");
    assert_eq!(gate_rows(&db, writer).await, 7);
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_lands_nothing_and_resumes_without_repeats() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    append(&store, (0..3).map(attempt));
    write_criteria(&store, r#"{"w 1f": {"items": ["#);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    assert!(sync.sync_domains().await.remove(0).is_err());
    assert_eq!(
        gate_rows(&db, writer).await,
        0,
        "a failed pass lands nothing"
    );

    write_criteria(&store, TWO_CRITERIA);
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(resumed.sent, 5);

    // Rows lost from the copy are sent again, and only those.
    sqlx::query("DELETE FROM keyed_rows WHERE kind = $1 AND row_key = ANY($2)")
        .bind(GATE_ATTEMPTS.code())
        .bind(vec![
            0_u64.to_be_bytes().to_vec(),
            2_u64.to_be_bytes().to_vec(),
        ])
        .execute(&db.admin)
        .await
        .unwrap();
    let refill = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((refill.sent, refill.deleted), (2, 0));
    assert_eq!(gate_rows(&db, writer).await, 5);
    db.close().await;
}

#[tokio::test]
async fn verify_is_clean_when_matching_or_behind() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    append(&store, (0..2).map(attempt));
    write_criteria(&store, TWO_CRITERIA);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();

    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!(check.domain, "gate");
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 4));

    append(&store, [attempt(2)]);
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert_eq!(behind.domains[0].to_sync, 1);
    assert!(behind.is_clean(), "a copy behind is clean");

    sync.sync_domains().await.remove(0).unwrap();
    let caught_up = &sync.verify_all().await.domains[0];
    assert_eq!(
        (caught_up.finding(), caught_up.matching),
        (DomainFinding::Match, 5)
    );
    db.close().await;
}

#[tokio::test]
async fn a_tampered_row_is_a_mismatch_refuses_primary_and_a_repair_resends_it() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    append(&store, (0..2).map(attempt));
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    sqlx::query(
        "UPDATE keyed_rows SET body = set_byte(body, 29, get_byte(body, 29) # 255) \
         WHERE kind = $1 AND row_key = $2",
    )
    .bind(GATE_ATTEMPTS.code())
    .bind(1_u64.to_be_bytes().to_vec())
    .execute(&db.admin)
    .await
    .unwrap();
    let report = sync.verify_all().await;
    assert!(!report.is_clean());
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let first = check.first_bad.clone().unwrap();
    assert!(first.starts_with("gate_attempts/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("the gate copy has 1 bad row(s)"), "{why}");

    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn bodies_leave_sealed_and_digests_are_keyed() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    append(&store, (0..2).map(attempt));
    write_criteria(&store, TWO_CRITERIA);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let stored: Vec<(i16, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT kind, digest, body FROM keyed_rows WHERE writer_id = $1 ORDER BY kind, row_key",
    )
    .bind(writer)
    .fetch_all(&db.admin)
    .await
    .unwrap();
    let local = GateLearning::of_store(&store).rows().unwrap();
    assert_eq!(stored.len(), local.len());
    let cipher = store.cipher().unwrap();
    for ((kind, digest, body), row) in stored.iter().zip(&local) {
        assert_eq!(*kind, row.table.code());
        assert_eq!(digest.as_slice(), cipher.digest(&row.plain).as_slice());
        assert_ne!(body, &row.plain);
        let shows = |needle: &[u8]| body.windows(needle.len()).any(|w| w == needle);
        assert!(!shows(b"marker-"), "a body says what it holds");
        assert!(!digest.windows(7).any(|w| w == b"marker-"));
    }
    db.close().await;
}

#[tokio::test]
async fn a_secondary_lists_the_same_gate_rows() {
    let (dir, store) = local();
    append(&store, (0..3).map(attempt));
    write_criteria(&store, TWO_CRITERIA);
    let scratch = tempfile::tempdir().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();
    let from_primary = GateLearning::of_store(&store).rows().unwrap();
    let from_secondary = GateLearning::of_store(&secondary).rows().unwrap();
    assert_eq!(from_primary.len(), 5);
    assert_eq!(from_primary, from_secondary);
}
