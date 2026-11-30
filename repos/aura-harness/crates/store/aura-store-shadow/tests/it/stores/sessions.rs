//! The sessions domain against a real local data directory and a
//! throwaway Postgres: the first copy, resuming, verify, sealing,
//! chunking and dedupe, the file cutoff, local deletes and files rewritten
//! mid-pass. Small limits stand in for the real 64 KiB, 8 MB and 50 MB
//! (the real cutoff is a unit test).

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Table, Uuid};
use aura_store_db::{RocksStore, SealCipher};
use aura_store_shadow::stores::sessions::{Limits, Sessions, CHAT_NOTES, SESSION_CHECKPOINTS};
use aura_store_shadow::{BlobSource, Domain, DomainFinding, LocalRow, ShadowSync};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const AGENT: &str = "aa00000000000000000000000000000000000000000000000000000000000001";

/// Marks every session's content, so a test can look for it in Postgres.
const SECRET: &[u8] = b"SECRET-SESSION-TEXT ";

/// 16 bytes in a row, pieces of 64, blobs up to 256.
const SMALL: Limits = Limits {
    inline_max: 16,
    chunk: 64,
    file_max: 256,
};

/// `len` bytes of session text, varied by `seed`.
fn text(len: usize, seed: u8) -> Vec<u8> {
    let mut out: Vec<u8> = SECRET.iter().cycle().take(len).copied().collect();
    if let Some(first) = out.first_mut() {
        *first = seed;
    }
    out
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join("sessions").join(AGENT).join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, bytes).unwrap();
    path
}

fn sessions(store: &RocksStore, dir: &Path) -> Arc<dyn Domain> {
    Arc::new(Sessions::new(store, dir).with_limits(SMALL))
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, domain: Arc<dyn Domain>) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(Uuid::now_v7())
        .with_domains(vec![domain])
}

async fn count(db: &TestDb, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&db.admin).await.unwrap()
}

/// A checkpoint of 3 pieces, the inline pointer, and notes of 2 pieces.
fn three_files(dir: &Path) {
    write(dir, "1700.json", &text(150, b'1'));
    write(dir, "current", b"1700");
    write(dir, "notes.jsonl", &text(100, b'n'));
}

#[tokio::test]
async fn the_first_copy_sends_rows_and_chunks_once_and_verifies_clean() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    three_files(dir.path());
    let sync = syncing(&db, &store, sessions(&store, dir.path())).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.rows, first.sent, first.deleted), (3, 3 + 5, 0));
    assert_eq!(count(&db, "SELECT count(*) FROM blobs").await, 5);
    let kinds: Vec<i16> = sqlx::query_scalar("SELECT kind FROM keyed_rows ORDER BY kind, row_key")
        .fetch_all(&db.admin)
        .await
        .unwrap();
    let (sessions, notes) = (SESSION_CHECKPOINTS.code(), CHAT_NOTES.code());
    assert_eq!(kinds, [sessions, sessions, notes]);

    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((again.sent, again.deleted), (0, 0), "nothing changed");
    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!(check.finding(), DomainFinding::Match);
    assert_eq!((check.domain, check.matching), ("sessions", 3 + 5));
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_resumes_with_only_what_is_missing() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    three_files(dir.path());
    let sync = syncing(&db, &store, sessions(&store, dir.path())).await;
    sync.sync_domains().await.remove(0).unwrap();

    // As if the pass stopped part way: two chunks and a row never landed.
    sqlx::query("DELETE FROM blobs WHERE chunk = 1")
        .execute(&db.admin)
        .await
        .unwrap();
    sqlx::query("DELETE FROM keyed_rows WHERE row_key = $1")
        .bind(format!("{AGENT}/current").into_bytes())
        .execute(&db.admin)
        .await
        .unwrap();
    let behind = sync.verify_all().await;
    assert!(behind.is_clean(), "a copy behind is clean: {behind:?}");
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert_eq!(behind.domains[0].to_sync, 3);

    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (resumed.sent, resumed.deleted),
        (3, 0),
        "two chunks, one row"
    );
    assert_eq!(count(&db, "SELECT count(*) FROM blobs").await, 5);
    let check = &sync.verify_all().await.domains[0];
    assert_eq!(check.finding(), DomainFinding::Match);
    db.close().await;
}

#[tokio::test]
async fn a_tampered_chunk_is_bad_refuses_primary_and_a_repair_puts_it_right() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    three_files(dir.path());
    let sync = syncing(&db, &store, sessions(&store, dir.path())).await;
    sync.sync_domains().await.remove(0).unwrap();

    sqlx::query(
        "UPDATE blobs SET body = set_byte(body, 29, get_byte(body, 29) # 255) \
         WHERE chunk = 2",
    )
    .execute(&db.admin)
    .await
    .unwrap();
    let report = sync.verify_all().await;
    assert!(!report.is_clean());
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let first = check.first_bad.clone().unwrap();
    assert!(
        first.starts_with("blobs/") && first.ends_with(":2"),
        "{first}"
    );
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("bad row"), "{why}");

    let quick = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(quick.sent, 0, "a pass by digests can't see it");
    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn a_tampered_row_is_bad() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    three_files(dir.path());
    let sync = syncing(&db, &store, sessions(&store, dir.path())).await;
    sync.sync_domains().await.remove(0).unwrap();

    sqlx::query("UPDATE keyed_rows SET body = set_byte(body, 29, get_byte(body, 29) # 255)")
        .execute(&db.admin)
        .await
        .unwrap();
    let check = &sync.verify_all().await.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 3));
    assert!(check.first_bad.as_deref().unwrap().starts_with("sessions/"));
    db.close().await;
}

#[tokio::test]
async fn every_body_is_sealed_and_every_hash_32_bytes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    three_files(dir.path());
    let sync = syncing(&db, &store, sessions(&store, dir.path())).await;
    sync.sync_domains().await.remove(0).unwrap();

    let rows: Vec<(Vec<u8>, Vec<u8>)> = sqlx::query_as("SELECT digest, body FROM keyed_rows")
        .fetch_all(&db.admin)
        .await
        .unwrap();
    let chunks: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> =
        sqlx::query_as("SELECT hash, digest, body FROM blobs")
            .fetch_all(&db.admin)
            .await
            .unwrap();
    assert_eq!((rows.len(), chunks.len()), (3, 5));
    let bodies = rows
        .iter()
        .map(|(_, body)| body)
        .chain(chunks.iter().map(|(_, _, body)| body));
    for body in bodies {
        assert!(SealCipher::is_sealed(body));
        assert!(
            !contains(body, &SECRET[..8]),
            "no session text in the clear"
        );
        assert!(!contains(body, b"1700"), "not even the pointer");
    }
    for digest in rows
        .iter()
        .map(|(d, _)| d)
        .chain(chunks.iter().map(|(_, d, _)| d))
    {
        assert_eq!(digest.len(), 32);
    }
    assert!(chunks.iter().all(|(hash, _, _)| hash.len() == 32));
    db.close().await;
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

#[tokio::test]
async fn equal_sessions_share_one_blob_and_a_large_file_stays_a_file() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    write(dir.path(), "1.json", &text(100, b's'));
    write(dir.path(), "2.json", &text(100, b's'));
    write(dir.path(), "3.json", &text(257, b'f'));
    let sync = syncing(&db, &store, sessions(&store, dir.path())).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.rows, first.sent), (3, 3 + 2));
    assert_eq!(
        count(&db, "SELECT count(DISTINCT hash) FROM blobs").await,
        1
    );
    assert_eq!(count(&db, "SELECT count(*) FROM blobs").await, 2);
    let check = &sync.verify_all().await.domains[0];
    assert_eq!(
        (check.finding(), check.matching),
        (DomainFinding::Match, 3 + 2)
    );
    db.close().await;
}

#[tokio::test]
async fn a_session_deleted_locally_leaves_the_copy_with_its_blob() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    let gone = write(dir.path(), "1.json", &text(150, b'1'));
    write(dir.path(), "2.json", &text(100, b'2'));
    let sync = syncing(&db, &store, sessions(&store, dir.path())).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(count(&db, "SELECT count(*) FROM blobs").await, 3 + 2);

    std::fs::remove_file(gone).unwrap();
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    let pass = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((pass.rows, pass.sent, pass.deleted), (1, 0, 1 + 3));
    assert_eq!(count(&db, "SELECT count(*) FROM blobs").await, 2);
    assert_eq!(count(&db, "SELECT count(*) FROM keyed_rows").await, 1);
    assert!(dir
        .path()
        .join("sessions")
        .join(AGENT)
        .join("2.json")
        .is_file());
    db.close().await;
}

/// [`Sessions`] whose file is rewritten right after it is listed, as a
/// turn ending mid-pass would.
struct Rewritten {
    inner: Sessions,
    path: PathBuf,
    then: Vec<u8>,
}

impl Domain for Rewritten {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn tables(&self) -> &'static [Table] {
        self.inner.tables()
    }

    fn rows(&self) -> Result<Vec<LocalRow>, String> {
        let rows = self.inner.rows();
        std::fs::write(&self.path, &self.then).unwrap();
        rows
    }

    fn blobs(&self) -> Option<&dyn BlobSource> {
        self.inner.blobs()
    }
}

#[tokio::test]
async fn a_file_rewritten_mid_pass_is_never_sent_wrong() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    let path = write(dir.path(), "1.json", &text(150, b'1'));
    let rewritten: Arc<dyn Domain> = Arc::new(Rewritten {
        inner: Sessions::new(&store, dir.path()).with_limits(SMALL),
        path,
        then: text(150, b'2'),
    });
    let sync = syncing(&db, &store, rewritten).await;
    let pass = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        pass.sent, 1,
        "the row, but none of the changed file's chunks"
    );
    assert_eq!(count(&db, "SELECT count(*) FROM blobs").await, 0);

    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let steady = ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer_of(&db).await)
        .with_domains(vec![sessions(&store, dir.path())]);
    let behind = steady.verify_all().await;
    assert!(behind.is_clean(), "{behind:?}");
    let next = steady.sync_domains().await.remove(0).unwrap();
    assert_eq!((next.sent, next.deleted), (1 + 3, 0));
    assert_eq!(
        steady.verify_all().await.domains[0].finding(),
        DomainFinding::Match
    );
    db.close().await;
}

/// The one writer that has copied rows so far.
async fn writer_of(db: &TestDb) -> Uuid {
    sqlx::query_scalar("SELECT DISTINCT writer_id FROM keyed_rows")
        .fetch_one(&db.admin)
        .await
        .unwrap()
}
