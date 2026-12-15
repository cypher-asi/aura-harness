//! The hub's cloud state against a throwaway Postgres: its first copy, a
//! resumed one, verification and its sealed columns. The cloud home is a
//! temp dir of its own, as `AURA_HOME/cloud` is beside the data dir.

use crate::pg::TestDb;
use crate::sync::local;
use aura_core_types::AgentId;
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::RocksStore;
use aura_store_shadow::stores::cloud::{
    CloudState, CLOUD_PLACEMENTS, CLOUD_SAVED_PATCHES, CLOUD_SNAPSHOTS,
};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use std::path::Path;
use std::sync::Arc;

const SAVED_PATCH: &str = "at-sleep.json";

/// A copied row as stored: its kind, key, digest and body.
type StoredRow = (i16, Vec<u8>, Vec<u8>, Vec<u8>);

/// A placements file of `agents`, each named so its body says
/// `marker-`.
fn placements(agents: &[(AgentId, &str)]) -> String {
    let agents: Vec<String> = agents
        .iter()
        .map(|(agent, machine)| {
            format!(
                r#""{}": {{"zns": "0://marker-zns", "name": "marker-name", "machine": "{machine}"}}"#,
                agent.to_hex()
            )
        })
        .collect();
    format!(
        r#"{{"agents": {{{}}}, "projects": {{"p1": "Cloud"}}, "install": "marker-install"}}"#,
        agents.join(", ")
    )
}

const SNAPSHOTS: &str = r#"{"records": {"base": {"name": "marker-snapshot", "version": 3}}}"#;

fn write(home: &Path, file: &str, bytes: &[u8]) {
    let path = home.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn save_patch(home: &Path, agent: AgentId) {
    let patch =
        br#"{"saved_ms": 1, "patch": {"base_commit": "c0", "patch": "marker-diff", "files": []}}"#;
    write(home, &format!("{}/{SAVED_PATCH}", agent.to_hex()), patch);
    write(
        home,
        &format!("{}/branch-1.bundle", agent.to_hex()),
        b"BUNDLE-BYTES",
    );
}

/// A cloud home with two placed agents, the snapshot index and a saved
/// patch for the first: 6 rows.
fn cloud_home() -> (tempfile::TempDir, [AgentId; 2]) {
    let home = tempfile::tempdir().unwrap();
    let agents = [AgentId::generate(), AgentId::generate()];
    let listed = [(agents[0], "m-1"), (agents[1], "m-2")];
    write(
        home.path(),
        "placements.json",
        placements(&listed).as_bytes(),
    );
    write(home.path(), "snapshots.json", SNAPSHOTS.as_bytes());
    save_patch(home.path(), agents[0]);
    (home, agents)
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, home: &Path, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let cloud: Arc<dyn Domain> = Arc::new(CloudState::in_dir(home));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![cloud])
}

async fn cloud_rows(db: &TestDb, writer: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind IN ($2, $3, $4)",
    )
    .bind(writer)
    .bind(CLOUD_PLACEMENTS.code())
    .bind(CLOUD_SNAPSHOTS.code())
    .bind(CLOUD_SAVED_PATCHES.code())
    .fetch_one(&db.admin)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_first_copy_sends_every_row_once_then_only_changes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (home, agents) = cloud_home();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, home.path(), writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.rows, first.sent), ("cloud", 6, 6));
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((again.sent, again.deleted), (0, 0), "nothing changed");

    let moved = [(agents[0], "m-1"), (agents[1], "m-3")];
    write(
        home.path(),
        "placements.json",
        placements(&moved).as_bytes(),
    );
    let one = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((one.sent, one.deleted), (1, 0), "one agent moved");

    let patch = home.path().join(agents[0].to_hex()).join(SAVED_PATCH);
    std::fs::remove_file(&patch).unwrap();
    let gone = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((gone.rows, gone.sent, gone.deleted), (5, 0, 1));
    assert_eq!(cloud_rows(&db, writer).await, 5);
    let bundle = home.path().join(agents[0].to_hex()).join("branch-1.bundle");
    assert!(bundle.exists(), "nothing local is deleted");
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_lands_nothing_and_resumes_without_repeats() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (home, _agents) = cloud_home();
    write(home.path(), "snapshots.json", br#"{"records": {"#);
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, home.path(), writer).await;

    assert!(sync.sync_domains().await.remove(0).is_err());
    assert_eq!(
        cloud_rows(&db, writer).await,
        0,
        "a failed pass lands nothing"
    );

    write(home.path(), "snapshots.json", SNAPSHOTS.as_bytes());
    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(first.sent, 6);

    // A pass cut off after some rows landed: drop two of them.
    sqlx::query("DELETE FROM keyed_rows WHERE kind = $1 AND row_key = ANY($2)")
        .bind(CLOUD_PLACEMENTS.code())
        .bind(vec![b"install".to_vec(), b"projects/p1".to_vec()])
        .execute(&db.admin)
        .await
        .unwrap();
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (resumed.sent, resumed.deleted),
        (2, 0),
        "only what is missing"
    );
    assert_eq!(cloud_rows(&db, writer).await, 6);
    db.close().await;
}

#[tokio::test]
async fn verify_is_clean_when_matching_or_behind() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (home, agents) = cloud_home();
    let sync = syncing(&db, &store, home.path(), Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();

    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!(check.domain, "cloud");
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 6));

    save_patch(home.path(), agents[1]);
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert_eq!(behind.domains[0].to_sync, 1);
    assert!(behind.is_clean(), "a copy behind is clean");
    db.close().await;
}

#[tokio::test]
async fn a_tampered_row_is_a_mismatch_refuses_primary_and_a_repair_resends_it() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (home, agents) = cloud_home();
    let sync = syncing(&db, &store, home.path(), Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    let key = format!("agents/{}", agents[1].to_hex()).into_bytes();
    sqlx::query(
        "UPDATE keyed_rows SET body = set_byte(body, 29, get_byte(body, 29) # 255) \
         WHERE kind = $1 AND row_key = $2",
    )
    .bind(CLOUD_PLACEMENTS.code())
    .bind(&key)
    .execute(&db.admin)
    .await
    .unwrap();
    let report = sync.verify_all().await;
    assert!(!report.is_clean());
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let first = check.first_bad.clone().unwrap();
    assert!(first.starts_with("cloud_placements/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("the cloud copy has 1 bad row(s)"), "{why}");

    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn bodies_leave_sealed_digests_are_keyed_and_bundles_stay_home() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let (home, _agents) = cloud_home();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, home.path(), writer).await;
    sync.sync_domains().await.remove(0).unwrap();

    let stored: Vec<StoredRow> = sqlx::query_as(
        "SELECT kind, row_key, digest, body FROM keyed_rows WHERE writer_id = $1 \
         ORDER BY kind, row_key",
    )
    .bind(writer)
    .fetch_all(&db.admin)
    .await
    .unwrap();
    let local = CloudState::in_dir(home.path()).rows().unwrap();
    assert_eq!(stored.len(), local.len());
    let cipher = store.cipher().unwrap();
    for ((kind, key, digest, body), row) in stored.iter().zip(&local) {
        assert_eq!((*kind, key), (row.table.code(), &row.key));
        assert_eq!(digest.as_slice(), cipher.digest(&row.plain).as_slice());
        assert_eq!(cipher.open(body).unwrap(), row.plain);
        let shows = |bytes: &[u8], needle: &[u8]| bytes.windows(needle.len()).any(|w| w == needle);
        assert!(!shows(body, b"marker-"), "a body says what it holds");
        assert!(!shows(digest, b"marker-"));
        assert!(!shows(&row.plain, b"BUNDLE-BYTES"), "a bundle was read");
    }
    db.close().await;
}
