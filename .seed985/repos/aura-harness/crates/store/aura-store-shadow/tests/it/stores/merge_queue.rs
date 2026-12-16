//! The merge queue's copy against a real queue, written by the queue's
//! own store, and a throwaway Postgres: the first copy, resuming without
//! repeats, verify behind and bad, and the queue's files left as they are.

use crate::pg::TestDb;
use crate::sync::local;
use aura_db::{ensure_personal_org, Uuid};
use aura_exec_merge_queue::{MergeRequest, Origin, QueueState, QueueStore, QueuedPush, RunOutcome};
use aura_store_db::agents::{AgentStore, ProjectRecord, RegistryDiff};
use aura_store_db::RocksStore;
use aura_store_shadow::stores::merge_queue::{MergeQueues, MERGE_HISTORY, MERGE_QUEUES};
use aura_store_shadow::{Domain, DomainFinding, ShadowSync};
use chrono::DateTime;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const QUEUE_FILE: &str = "merge-queue.json";
const HISTORY_FILE: &str = "merge-history.jsonl";

/// A repo folder (a bare `.git` directory is all the copy looks for) in
/// the registry as a project; returns the queue's dir in it.
fn repo_in_registry(store: &RocksStore, top: &Path) -> PathBuf {
    std::fs::create_dir_all(top.join(".git")).unwrap();
    let project = ProjectRecord {
        id: "p1".to_string(),
        folder: top.to_path_buf(),
        created_at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
        position: 0,
        removed: false,
    };
    let diff = RegistryDiff {
        projects_put: vec![project],
        ..RegistryDiff::default()
    };
    AgentStore::for_store(store).apply(&diff).unwrap();
    top.join(".git").join("aura")
}

/// Finish `n` more entries and archive all but the newest `keep`, as the
/// queue does.
fn finish(queue: &QueueStore, n: u64, keep: usize) -> QueueState {
    let (state, ()) = queue
        .update_archiving(keep, |state| {
            let now = chrono::Utc::now();
            for _ in 0..n {
                let request = MergeRequest {
                    push: QueuedPush {
                        branch: format!("aura/b{}", state.next_seq),
                        head: "h".into(),
                        remote: None,
                    },
                    origin: Origin::default(),
                };
                let id = state.enqueue(request, now).id().clone();
                state.claim_next(now);
                state.finish(&id, RunOutcome::Failed("x".into()), now);
            }
        })
        .unwrap();
    state
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let queues: Arc<dyn Domain> = Arc::new(MergeQueues::new(Arc::clone(store), false));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(Uuid::now_v7())
        .with_domains(vec![queues])
}

/// Every file of `dir` with its bytes.
fn files(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let entry = entry.unwrap();
            let name = entry.file_name().to_string_lossy().into_owned();
            (name, std::fs::read(entry.path()).unwrap_or_default())
        })
        .collect()
}

/// The first `merge_history` row's key, as Postgres orders them.
const FIRST_LINE: &str =
    "(SELECT row_key FROM keyed_rows WHERE kind = 41 ORDER BY row_key LIMIT 1)";

#[test]
fn the_rows_are_the_queue_file_and_its_committed_history_as_stored() {
    let (dir, store) = local();
    let queue_dir = repo_in_registry(&store, &dir.path().join("repo"));
    let queue = QueueStore::new(&queue_dir);
    let state = finish(&queue, 10, 3);
    assert_eq!(state.history.count, 7);

    let rows = MergeQueues::new(Arc::clone(&store), false).rows().unwrap();
    let file = std::fs::read(queue_dir.join(QUEUE_FILE)).unwrap();
    let history = std::fs::read(queue_dir.join(HISTORY_FILE)).unwrap();
    let lines: Vec<&[u8]> = history
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(rows[0].table, MERGE_QUEUES);
    assert_eq!(rows[0].plain, file);
    let copied: Vec<&[u8]> = rows[1..].iter().map(|row| row.plain.as_slice()).collect();
    assert_eq!(copied, lines);
    assert!(rows[1..].iter().all(|row| row.table == MERGE_HISTORY));
}

#[tokio::test]
async fn a_secondary_lists_the_same_rows() {
    let (dir, store) = local();
    let queue_dir = repo_in_registry(&store, &dir.path().join("repo"));
    finish(&QueueStore::new(&queue_dir), 4, 1);
    let scratch = tempfile::tempdir().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();
    let primary_rows = MergeQueues::new(Arc::clone(&store), false).rows().unwrap();
    let secondary_rows = MergeQueues::new(Arc::new(secondary), true).rows().unwrap();
    assert_eq!(primary_rows.len(), 4, "the queue file and three lines");
    assert_eq!(primary_rows, secondary_rows);
}

#[tokio::test]
async fn the_queue_is_copied_once_and_a_resumed_pass_sends_only_what_is_missing() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    let queue = QueueStore::new(repo_in_registry(&store, &dir.path().join("repo")));
    finish(&queue, 10, 3);
    let sync = syncing(&db, &store).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (first.domain, first.rows, first.sent),
        ("merge-queue", 8, 8)
    );
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing changed, nothing sent"
    );
    let check = sync.verify_all().await;
    assert_eq!(check.domains[0].finding(), DomainFinding::Match);
    assert_eq!(check.domains[0].matching, 8);

    // More landings: only the new lines and the changed queue file go.
    finish(&queue, 5, 3);
    let more = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((more.rows, more.sent, more.deleted), (13, 6, 0));

    // A pass cut short leaves rows unsent; the next sends just those.
    sqlx::query(&format!(
        "DELETE FROM keyed_rows WHERE kind = 41 AND row_key = {FIRST_LINE}"
    ))
    .execute(&db.admin)
    .await
    .unwrap();
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((resumed.sent, resumed.deleted), (1, 0));
    let copied: i64 = sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE kind IN (40, 41)")
        .fetch_one(&db.admin)
        .await
        .unwrap();
    assert_eq!(copied, 13, "every row once");
    assert_eq!(
        sync.verify_all().await.domains[0].finding(),
        DomainFinding::Match
    );
    db.close().await;
}

#[tokio::test]
async fn new_history_is_behind_and_clean_and_a_tampered_line_is_bad_until_repaired() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    let queue = QueueStore::new(repo_in_registry(&store, &dir.path().join("repo")));
    finish(&queue, 6, 2);
    let sync = syncing(&db, &store).await;
    sync.sync_domains().await.remove(0).unwrap();

    finish(&queue, 3, 2);
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert!(behind.is_clean(), "a copy behind is clean");
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    // Flip one byte of a sealed history line in Postgres.
    sqlx::query(&format!(
        "UPDATE keyed_rows SET body = set_byte(body, 30, get_byte(body, 30) # 255) \
         WHERE kind = 41 AND row_key = {FIRST_LINE}"
    ))
    .execute(&db.admin)
    .await
    .unwrap();
    let bad = sync.verify_all().await;
    assert_eq!(bad.domains[0].finding(), DomainFinding::Bad);
    let first = bad.domains[0].first_bad.clone().unwrap();
    assert!(first.starts_with("merge_history/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(
        why.contains("the merge-queue copy has 1 bad row(s)"),
        "{why}"
    );

    let quick = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(quick.sent, 0, "a pass by digests can't see it");
    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn copying_and_verifying_leave_the_queue_files_as_they_are() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (dir, store) = local();
    let queue_dir = repo_in_registry(&store, &dir.path().join("repo"));
    finish(&QueueStore::new(&queue_dir), 5, 2);
    let sync = syncing(&db, &store).await;

    let before = files(&queue_dir);
    sync.repair_domains().await.remove(0).unwrap();
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.verify_all().await.is_clean());
    assert_eq!(files(&queue_dir), before);

    // A queue file that doesn't read is copied as it is, not moved aside.
    std::fs::write(queue_dir.join(QUEUE_FILE), "{ half a").unwrap();
    let before = files(&queue_dir);
    let pass = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (pass.rows, pass.sent),
        (4, 1),
        "the queue row, history kept"
    );
    assert!(sync.verify_all().await.is_clean());
    assert_eq!(files(&queue_dir), before);
    db.close().await;
}
