//! File checkpoint metadata against a real local store and a throwaway
//! Postgres: its first copy, a resumed one, verification, its sealed
//! columns, and a secondary's listing.

use crate::pg::TestDb;
use crate::sync::local;
use aura_core_types::AgentId;
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::RocksStore;
use aura_store_shadow::stores::checkpoints::{FileCheckpointMeta, FILE_CHECKPOINTS};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const AGENT: AgentId = AgentId::new([0x5c; 32]);
const OTHER: AgentId = AgentId::new([0x2d; 32]);

fn agent_dir(store: &RocksStore, agent: AgentId) -> PathBuf {
    let data_dir: &Path = store.db_handle().path().parent().unwrap();
    data_dir.join("checkpoints").join(agent.to_hex())
}

/// A turn manifest as the terminal writes it, long enough that its sealed
/// body has a byte 30.
fn manifest(started_ms: u64, rewound: bool) -> String {
    format!(
        "{{\"version\":1,\"session_started_ms\":1,\"started_ms\":{started_ms},\
         \"message_index\":0,\"prompt\":\"marker-{started_ms} fix the build\",\
         \"prompt_hash\":\"ab\",\"files\":[{{\"path\":\"src/secret_path.rs\",\
         \"blob\":\"cd\"}}],\"rewound\":{rewound}}}"
    )
}

fn write_turn(store: &RocksStore, agent: AgentId, started_ms: u64, rewound: bool) {
    let turns = agent_dir(store, agent).join("turns");
    std::fs::create_dir_all(&turns).unwrap();
    let body = manifest(started_ms, rewound);
    std::fs::write(turns.join(format!("{started_ms}.json")), body).unwrap();
}

/// The file copies a checkpoint keeps; never part of the copy.
fn write_blob(store: &RocksStore, agent: AgentId, name: &str) {
    let blobs = agent_dir(store, agent).join("blobs");
    std::fs::create_dir_all(&blobs).unwrap();
    std::fs::write(blobs.join(name), b"marker-blob file contents").unwrap();
}

fn key(agent: AgentId, started_ms: u64) -> Vec<u8> {
    [agent.as_bytes().as_slice(), &started_ms.to_be_bytes()].concat()
}

/// Three turns over two agents, with their blobs.
fn three_turns(store: &RocksStore) {
    write_turn(store, AGENT, 100, false);
    write_turn(store, AGENT, 200, false);
    write_turn(store, OTHER, 150, false);
    write_blob(store, AGENT, "aa11");
    write_blob(store, OTHER, "bb22");
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let meta: Arc<dyn Domain> = Arc::new(FileCheckpointMeta::of_store(store));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![meta])
}

async fn checkpoint_rows(db: &TestDb, writer: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind = $2")
        .bind(writer)
        .bind(FILE_CHECKPOINTS.code())
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_first_copy_sends_every_manifest_once_then_only_changes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    three_turns(&store);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (first.domain, first.rows, first.sent),
        ("file checkpoints", 3, 3),
        "manifests only, not the blobs"
    );
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing new, nothing sent"
    );

    write_turn(&store, AGENT, 200, true);
    let rewound = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((rewound.rows, rewound.sent), (3, 1), "a rewritten manifest");
    write_turn(&store, OTHER, 300, false);
    write_blob(&store, OTHER, "cc33");
    let more = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((more.rows, more.sent), (4, 1), "a new turn");
    assert_eq!(checkpoint_rows(&db, writer).await, 4);
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_lands_nothing_and_resumes_without_repeats() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    three_turns(&store);
    // A manifest that can't be read (a folder in its place) fails the pass.
    let blocked = agent_dir(&store, OTHER).join("turns").join("400.json");
    std::fs::create_dir_all(&blocked).unwrap();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    assert!(sync.sync_domains().await.remove(0).is_err());
    assert_eq!(
        checkpoint_rows(&db, writer).await,
        0,
        "a failed pass lands nothing"
    );

    std::fs::remove_dir(&blocked).unwrap();
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(resumed.sent, 3);

    // Rows lost from the copy are sent again, and only those.
    sqlx::query("DELETE FROM keyed_rows WHERE kind = $1 AND row_key = ANY($2)")
        .bind(FILE_CHECKPOINTS.code())
        .bind(vec![key(AGENT, 100), key(OTHER, 150)])
        .execute(&db.admin)
        .await
        .unwrap();
    let refill = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((refill.sent, refill.deleted), (2, 0));
    assert_eq!(checkpoint_rows(&db, writer).await, 3);
    db.close().await;
}

#[tokio::test]
async fn verify_is_clean_when_matching_or_behind() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    three_turns(&store);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();

    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!(check.domain, "file checkpoints");
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 3));

    write_turn(&store, AGENT, 500, false);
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
    three_turns(&store);
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    sqlx::query(
        "UPDATE keyed_rows SET body = set_byte(body, 29, get_byte(body, 29) # 255) \
         WHERE kind = $1 AND row_key = $2",
    )
    .bind(FILE_CHECKPOINTS.code())
    .bind(key(AGENT, 200))
    .execute(&db.admin)
    .await
    .unwrap();
    let report = sync.verify_all().await;
    assert!(!report.is_clean());
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let first = check.first_bad.clone().unwrap();
    assert!(first.starts_with("file_checkpoints/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(
        why.contains("the file checkpoints copy has 1 bad row(s)"),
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
    three_turns(&store);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let stored: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> = sqlx::query_as(
        "SELECT row_key, digest, body FROM keyed_rows WHERE writer_id = $1 AND kind = $2 \
         ORDER BY row_key",
    )
    .bind(writer)
    .bind(FILE_CHECKPOINTS.code())
    .fetch_all(&db.admin)
    .await
    .unwrap();
    let local = FileCheckpointMeta::of_store(&store).rows().unwrap();
    assert_eq!(stored.len(), local.len());
    let cipher = store.cipher().unwrap();
    for ((row_key, digest, body), row) in stored.iter().zip(&local) {
        assert_eq!(row_key, &row.key);
        assert_eq!(digest.as_slice(), cipher.digest(&row.plain).as_slice());
        assert_ne!(body, &row.plain);
        for needle in [&b"marker-"[..], b"secret_path"] {
            let shows = |bytes: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
            assert!(!shows(body), "a body says what it holds");
            assert!(!shows(digest), "a digest says what it holds");
        }
    }
    db.close().await;
}

#[tokio::test]
async fn a_secondary_lists_the_same_checkpoint_rows() {
    let (dir, store) = local();
    three_turns(&store);
    let scratch = tempfile::tempdir().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();
    let from_primary = FileCheckpointMeta::of_store(&store).rows().unwrap();
    let from_secondary = FileCheckpointMeta::of_store(&secondary).rows().unwrap();
    assert_eq!(from_primary.len(), 3);
    assert_eq!(from_primary, from_secondary);
}
