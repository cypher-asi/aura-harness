//! The process history and approval rules (`HistoryAndRules`) against a
//! real data directory and a throwaway Postgres: the first copy, a
//! resumed one, verification and what Postgres can see.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Table, Uuid};
use aura_store_db::RocksStore;
use aura_store_shadow::{
    Domain, DomainFinding, HistoryAndRules, ShadowSync, APPROVALS_FILE, PROCESS_HISTORY_FILE,
};
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

/// A command line no column but the sealed body may hold.
const SECRET_COMMAND: &str = "deploy --token=hunter2-marker";
/// A project folder no column but the sealed body may hold.
const SECRET_FOLDER: &str = "/home/someone/secret-project-marker";

fn finished(id: &str, started_ms: u64) -> Value {
    json!({
        "id": id,
        "kind": "command",
        "label": SECRET_COMMAND,
        "detail": SECRET_COMMAND,
        "status": "exited",
        "owner_agent_id": "ab",
        "owner_name": "agent a",
        "started_ms": started_ms,
        "ended_ms": started_ms + 5,
    })
}

fn write_history(dir: &Path, rows: &[Value]) {
    std::fs::write(
        dir.join(PROCESS_HISTORY_FILE),
        serde_json::to_vec(rows).unwrap(),
    )
    .unwrap();
}

fn write_rules(dir: &Path, tool: &str) {
    let mut projects = serde_json::Map::new();
    projects.insert(SECRET_FOLDER.to_string(), json!([{ "tool": tool }]));
    let rules = json!({ "projects": projects });
    std::fs::write(
        dir.join(APPROVALS_FILE),
        serde_json::to_vec_pretty(&rules).unwrap(),
    )
    .unwrap();
}

/// Three finished processes and one rules file in `dir`.
fn seed(dir: &Path) {
    write_history(
        dir,
        &[
            finished("cmd:03", 30),
            finished("turn:02", 20),
            finished("cmd:01", 10),
        ],
    );
    write_rules(dir, "read_file");
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, dir: &Path) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let domain: Arc<dyn Domain> = Arc::new(HistoryAndRules::new(dir));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(Uuid::now_v7())
        .with_domains(vec![domain])
}

async fn copied_rows(db: &TestDb) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE kind = ANY($1)")
        .bind(vec![
            Table::ProcessHistory.code(),
            Table::ApprovalRules.code(),
        ])
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

#[tokio::test]
async fn the_first_copy_sends_every_row_once_and_follows_new_processes() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    seed(dir.path());
    let sync = syncing(&db, &store, dir.path()).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (first.domain, first.rows, first.sent, first.deleted),
        ("process history and approvals", 4, 4, 0)
    );
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((again.sent, again.deleted), (0, 0), "nothing changed");

    // A new finished process pushes the oldest out: one row each way.
    write_history(
        dir.path(),
        &[
            finished("cmd:04", 40),
            finished("cmd:03", 30),
            finished("turn:02", 20),
        ],
    );
    let follow = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((follow.rows, follow.sent, follow.deleted), (4, 1, 1));
    assert_eq!(copied_rows(&db).await, 4);
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_lands_nothing_and_resumes_without_repeats() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    seed(dir.path());
    let sync = syncing(&db, &store, dir.path()).await;
    // The rules table goes after the history: the pass fails part way.
    let trigger = format!(
        "CREATE FUNCTION fail_rules() RETURNS trigger LANGUAGE plpgsql AS $$ \
         BEGIN IF NEW.kind = {} THEN RAISE EXCEPTION 'injected failure'; END IF; \
         RETURN NEW; END $$; \
         CREATE TRIGGER fail_rules BEFORE INSERT OR UPDATE ON keyed_rows \
         FOR EACH ROW EXECUTE FUNCTION fail_rules()",
        Table::ApprovalRules.code()
    );
    sqlx::raw_sql(&trigger).execute(&db.admin).await.unwrap();

    assert!(sync.sync_domains().await.remove(0).is_err());
    assert_eq!(copied_rows(&db).await, 0, "the history didn't land alone");

    sqlx::raw_sql("DROP TRIGGER fail_rules ON keyed_rows")
        .execute(&db.admin)
        .await
        .unwrap();
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((resumed.sent, resumed.deleted), (4, 0));
    let after = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(after.sent, 0, "a resumed copy repeats nothing");
    db.close().await;
}

#[tokio::test]
async fn verify_is_clean_behind_and_bad_and_a_repair_puts_it_right() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    seed(dir.path());
    let sync = syncing(&db, &store, dir.path()).await;
    sync.sync_domains().await.remove(0).unwrap();
    let clean = sync.verify_all().await;
    assert!(clean.is_clean(), "{clean:?}");
    assert_eq!(
        (clean.domains[0].finding(), clean.domains[0].matching),
        (DomainFinding::Match, 4)
    );
    assert!(sync.primary_check().await.is_ok());

    write_rules(dir.path(), "write_file");
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert!(behind.is_clean(), "a copy behind is clean");
    sync.sync_domains().await.remove(0).unwrap();

    sqlx::query(
        "UPDATE keyed_rows SET body = overlay(body PLACING '\\x00'::bytea FROM 30 FOR 1) \
         WHERE kind = $1",
    )
    .bind(Table::ProcessHistory.code())
    .execute(&db.admin)
    .await
    .unwrap();
    let bad = sync.verify_all().await;
    assert_eq!(bad.domains[0].finding(), DomainFinding::Bad);
    assert_eq!(bad.domains[0].bad, 3);
    let first = bad.domains[0].first_bad.clone().unwrap();
    assert!(first.starts_with("process_history/"), "{first}");
    assert!(sync.primary_check().await.is_err());

    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 3);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn an_unreadable_file_fails_the_pass_and_keeps_the_copy() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    seed(dir.path());
    let sync = syncing(&db, &store, dir.path()).await;
    sync.sync_domains().await.remove(0).unwrap();

    std::fs::write(dir.path().join(PROCESS_HISTORY_FILE), b"[{\"half").unwrap();
    let err = sync.sync_domains().await.remove(0).unwrap_err();
    assert!(err.to_string().contains(PROCESS_HISTORY_FILE), "{err}");
    assert_eq!(copied_rows(&db).await, 4, "nothing deleted");
    db.close().await;
}

#[tokio::test]
async fn postgres_sees_neither_commands_nor_folders() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    seed(dir.path());
    let sync = syncing(&db, &store, dir.path()).await;
    sync.sync_domains().await.remove(0).unwrap();

    let rows: Vec<(Vec<u8>, Vec<u8>, Vec<u8>)> =
        sqlx::query_as("SELECT row_key, digest, body FROM keyed_rows WHERE kind = ANY($1)")
            .bind(vec![
                Table::ProcessHistory.code(),
                Table::ApprovalRules.code(),
            ])
            .fetch_all(&db.admin)
            .await
            .unwrap();
    assert_eq!(rows.len(), 4);
    let cipher = store.cipher().cloned().unwrap();
    let local = HistoryAndRules::new(dir.path()).rows().unwrap();
    for (key, digest, body) in &rows {
        for column in [key, digest, body] {
            let text = String::from_utf8_lossy(column);
            assert!(!text.contains("hunter2"), "a command in the clear");
            assert!(!text.contains("secret-project"), "a folder in the clear");
        }
        let plain = cipher.open(body).unwrap();
        let ours = local.iter().find(|row| &row.key == key).unwrap();
        assert_eq!(plain, ours.plain, "the body opens to the local row");
        assert_eq!(digest.as_slice(), cipher.digest(&plain), "a keyed digest");
    }
    db.close().await;
}
