//! The owed reports against a real local store and a throwaway Postgres:
//! their first copy, a resumed one, verification and their sealed
//! columns.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::RocksStore;
use aura_store_shadow::stores::owed::{OwedReports, OWED_REPORTS};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::path::Path;
use std::sync::Arc;

const OWED: &str = "inbox-owed.json";

/// A copied row as stored: kind, key, digest, body.
type StoredRow = (i16, Vec<u8>, Vec<u8>, Vec<u8>);

/// An owed entry of agent `agent`, long enough that its sealed body has
/// a byte 30.
fn report(agent: &str, n: u32) -> String {
    format!(
        r#"{{"agent":"{agent}","id":"m{n}","kind":"request","from":"ffee","thread":"t{n}","subject":"marker-{n} fix the failing build","todo":null,"withdrawn":false}}"#
    )
}

/// The saved inbox owing `reports`, with queued work and mail that are
/// not copied.
fn write_owed(store: &RocksStore, reports: &[String]) {
    let file = format!(
        r#"{{"version":2,"owed":[{}],"queued":[{{"agent":"a1","text":"marker-q queued"}}],"outbox":[]}}"#,
        reports.join(",")
    );
    std::fs::write(data_dir(store).join(OWED), file).unwrap();
}

fn three(store: &RocksStore) {
    write_owed(store, &[report("a1", 0), report("a1", 1), report("b2", 2)]);
}

fn data_dir(store: &RocksStore) -> &Path {
    store.db_handle().path().parent().unwrap()
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let owed: Arc<dyn Domain> = Arc::new(OwedReports::of_store(store));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![owed])
}

async fn owed_rows(db: &TestDb, writer: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind = $2")
        .bind(writer)
        .bind(OWED_REPORTS.code())
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_first_copy_sends_every_report_once_then_only_changes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    three(&store);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (first.domain, first.rows, first.sent),
        ("owed reports", 3, 3)
    );
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing new, nothing sent"
    );

    // One answered, one new: one row sent, one deleted.
    write_owed(&store, &[report("a1", 0), report("b2", 2), report("b2", 3)]);
    let next = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((next.rows, next.sent, next.deleted), (3, 1, 1));
    assert_eq!(owed_rows(&db, writer).await, 3);
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_lands_nothing_and_resumes_without_repeats() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    std::fs::write(
        data_dir(&store).join(OWED),
        r#"{"version":2,"owed":[{"agent""#,
    )
    .unwrap();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    assert!(sync.sync_domains().await.remove(0).is_err());
    assert_eq!(
        owed_rows(&db, writer).await,
        0,
        "a failed pass lands nothing"
    );

    three(&store);
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(resumed.sent, 3);

    // A damaged file later fails the pass and deletes nothing.
    std::fs::write(data_dir(&store).join(OWED), "{").unwrap();
    assert!(sync.sync_domains().await.remove(0).is_err());
    assert_eq!(owed_rows(&db, writer).await, 3);

    // Rows lost from the copy are sent again, and only those.
    three(&store);
    sqlx::query("DELETE FROM keyed_rows WHERE kind = $1 AND row_key = ANY($2)")
        .bind(OWED_REPORTS.code())
        .bind(vec![b"a1/m0".to_vec(), b"b2/m2".to_vec()])
        .execute(&db.admin)
        .await
        .unwrap();
    let refill = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((refill.sent, refill.deleted), (2, 0));
    assert_eq!(owed_rows(&db, writer).await, 3);
    db.close().await;
}

#[tokio::test]
async fn verify_is_clean_when_matching_or_behind() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    three(&store);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();

    let report_now = sync.verify_all().await;
    assert!(report_now.is_clean(), "{report_now:?}");
    let check = &report_now.domains[0];
    assert_eq!(check.domain, "owed reports");
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 3));

    write_owed(
        &store,
        &[
            report("a1", 0),
            report("a1", 1),
            report("b2", 2),
            report("c3", 4),
        ],
    );
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert_eq!(behind.domains[0].to_sync, 1);
    assert!(behind.is_clean(), "a copy behind is clean");

    sync.sync_domains().await.remove(0).unwrap();
    let caught_up = &sync.verify_all().await.domains[0];
    assert_eq!(
        (caught_up.finding(), caught_up.matching),
        (DomainFinding::Match, 4)
    );
    db.close().await;
}

#[tokio::test]
async fn a_tampered_row_is_a_mismatch_refuses_primary_and_a_repair_resends_it() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    three(&store);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    sqlx::query(
        "UPDATE keyed_rows SET body = set_byte(body, 29, get_byte(body, 29) # 255) \
         WHERE kind = $1 AND row_key = $2",
    )
    .bind(OWED_REPORTS.code())
    .bind(b"a1/m1".to_vec())
    .execute(&db.admin)
    .await
    .unwrap();
    let report_now = sync.verify_all().await;
    assert!(!report_now.is_clean());
    let check = &report_now.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let first = check.first_bad.clone().unwrap();
    assert!(first.starts_with("owed_reports/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(
        why.contains("the owed reports copy has 1 bad row(s)"),
        "{why}"
    );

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
    three(&store);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let stored: Vec<StoredRow> = sqlx::query_as(
        "SELECT kind, row_key, digest, body FROM keyed_rows WHERE writer_id = $1 \
         ORDER BY kind, row_key",
    )
    .bind(writer)
    .fetch_all(&db.admin)
    .await
    .unwrap();
    let mut local_rows = OwedReports::of_store(&store).rows().unwrap();
    local_rows.sort_by(|a, b| a.key.cmp(&b.key));
    assert_eq!(stored.len(), local_rows.len());
    let cipher = store.cipher().unwrap();
    for ((kind, key, digest, body), row) in stored.iter().zip(&local_rows) {
        assert_eq!(*kind, OWED_REPORTS.code());
        assert_eq!(key, &row.key);
        assert_eq!(digest.as_slice(), cipher.digest(&row.plain).as_slice());
        assert_ne!(body, &row.plain);
        let shows = |needle: &[u8]| body.windows(needle.len()).any(|w| w == needle);
        assert!(!shows(b"marker-"), "a body says what it holds");
        assert!(!digest.windows(7).any(|w| w == b"marker-"));
    }
    db.close().await;
}

#[tokio::test]
async fn a_secondary_lists_the_same_owed_rows() {
    let (dir, store) = local();
    three(&store);
    let scratch = tempfile::tempdir().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();
    let from_primary = OwedReports::of_store(&store).rows().unwrap();
    let from_secondary = OwedReports::of_store(&secondary).rows().unwrap();
    assert_eq!(from_primary.len(), 3);
    assert_eq!(from_primary, from_secondary);
}
