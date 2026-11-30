//! The stores made of files (the hub's JSON files...) against a real
//! folder and a throwaway Postgres.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::ensure_personal_org;
use aura_store_shadow::{Domain, DomainFinding, FileGroup, Files, ShadowSync};
use std::path::Path;
use std::sync::Arc;

async fn syncing(db: &TestDb, dir: &Path, group: &'static FileGroup) -> ShadowSync {
    let (_store_dir, store) = local();
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let domain: Arc<dyn Domain> = Arc::new(Files::new(dir.to_path_buf(), group));
    ShadowSync::new(store, db.app.clone(), tenant)
        .unwrap()
        .with_domains(vec![domain])
}

async fn finding(sync: &ShadowSync) -> DomainFinding {
    sync.verify_all().await.domains[0].finding()
}

#[tokio::test]
async fn the_hub_files_are_copied_sealed_and_follow_edits_and_removal() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let history = dir.path().join("process_history.json");
    std::fs::write(&history, br#"[{"command":"cargo test"}]"#).unwrap();
    std::fs::write(dir.path().join("approvals.json"), br#"{"rules":[]}"#).unwrap();
    let sync = syncing(&db, dir.path(), &aura_store_shadow::HUB_FILES).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.rows, first.sent), ("hub files", 2, 2));
    assert_eq!(finding(&sync).await, DomainFinding::Match);
    let bodies: Vec<Vec<u8>> = sqlx::query_scalar("SELECT body FROM keyed_rows")
        .fetch_all(&db.admin)
        .await
        .unwrap();
    assert!(bodies
        .iter()
        .all(|b| !String::from_utf8_lossy(b).contains("cargo test")));

    std::fs::write(&history, br#"[{"command":"cargo build"}]"#).unwrap();
    assert_eq!(finding(&sync).await, DomainFinding::Behind);
    let edited = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((edited.sent, edited.deleted), (1, 0));
    std::fs::remove_file(&history).unwrap();
    let removed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((removed.rows, removed.deleted), (1, 1));
    assert_eq!(finding(&sync).await, DomainFinding::Match);
    db.close().await;
}

#[tokio::test]
async fn a_folder_without_the_files_copies_nothing_and_matches() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let sync = syncing(&db, dir.path(), &aura_store_shadow::HUB_FILES).await;
    let report = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((report.rows, report.sent), (0, 0));
    assert_eq!(finding(&sync).await, DomainFinding::Match);
    db.close().await;
}

#[tokio::test]
async fn the_owed_reports_are_copied_as_they_change() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let owed = dir.path().join("inbox-owed.json");
    std::fs::write(&owed, br#"{"owed":[{"to":"COO2"}]}"#).unwrap();
    let sync = syncing(&db, dir.path(), &aura_store_shadow::OWED_REPORTS).await;
    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.sent), ("owed reports", 1));
    std::fs::write(&owed, br#"{"owed":[]}"#).unwrap();
    assert_eq!(sync.sync_domains().await.remove(0).unwrap().sent, 1);
    assert_eq!(finding(&sync).await, DomainFinding::Match);
    db.close().await;
}

#[tokio::test]
async fn the_integrations_settings_and_keys_are_copied_from_their_folder() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("integrations");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("config.json"), br#"{"github":{}}"#).unwrap();
    std::fs::write(folder.join("secrets.sealed"), b"AURASEAL already sealed").unwrap();
    let sync = syncing(&db, dir.path(), &aura_store_shadow::INTEGRATIONS).await;
    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (first.domain, first.rows, first.sent),
        ("integrations", 2, 2)
    );
    assert_eq!(finding(&sync).await, DomainFinding::Match);
    db.close().await;
}

#[tokio::test]
async fn sessions_are_copied_by_stamp_and_a_row_lost_in_postgres_is_sent_again() {
    use aura_store_shadow::Tree;

    let Some(db) = TestDb::open().await else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let agent = dir.path().join("sessions").join("ab");
    std::fs::create_dir_all(&agent).unwrap();
    std::fs::write(agent.join("100.json"), br#"{"messages":["hello"]}"#).unwrap();
    std::fs::write(agent.join("notes.jsonl"), b"{\"note\":1}\n").unwrap();
    let (_store_dir, store) = local();
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let tree: Arc<dyn Domain> = Arc::new(Tree::new(
        dir.path().to_path_buf(),
        &aura_store_shadow::SESSIONS,
    ));
    let sync = ShadowSync::new(store, db.app.clone(), tenant)
        .unwrap()
        .with_domains(vec![tree]);

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.rows, first.sent), ("sessions", 2, 2));
    assert_eq!(sync.sync_domains().await.remove(0).unwrap().sent, 0);
    assert_eq!(finding(&sync).await, DomainFinding::Match);

    std::fs::write(agent.join("100.json"), br#"{"messages":["hello","again"]}"#).unwrap();
    assert_eq!(sync.sync_domains().await.remove(0).unwrap().sent, 1);

    // Unchanged here, lost there: the pass reads its body after all.
    sqlx::query("DELETE FROM keyed_rows")
        .execute(&db.admin)
        .await
        .unwrap();
    assert_eq!(sync.sync_domains().await.remove(0).unwrap().sent, 2);
    assert_eq!(finding(&sync).await, DomainFinding::Match);
    db.close().await;
}
