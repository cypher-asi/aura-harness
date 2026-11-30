//! The workflows store against a real local store and a throwaway
//! Postgres: its first copy, a resumed one, verification, its sealed
//! columns, and the local rows left as they are.

use crate::pg::TestDb;
use crate::sync::local;
use aura_core_workflows::{
    Graph, IgnitionFireKind, NodeId, RunEvent, RunId, RunStatus, Workflow, WorkflowId,
    WorkflowVersion,
};
use aura_db::{ensure_personal_org, Table, Uuid};
use aura_store_db::workflows::{ScheduleState, WorkflowStore};
use aura_store_db::RocksStore;
use aura_store_shadow::{Domain, DomainFinding, ShadowSync, Workflows};
use std::sync::Arc;

fn nightly() -> Workflow {
    Workflow {
        id: WorkflowId::new("nightly").unwrap(),
        name: "marker-name Nightly".to_string(),
        description: String::new(),
        version: WorkflowVersion(1),
        enabled: false,
        graph: Graph::default(),
        project_id: None,
        created_at_ms: 1,
        updated_at_ms: 1,
    }
}

/// The run's events so far: started, a node started, and with `finished`
/// the run's end.
fn events(finished: bool) -> Vec<RunEvent> {
    let mut events = vec![
        RunEvent::Started {
            run_id: RunId::new("run-1").unwrap(),
            workflow_id: WorkflowId::new("nightly").unwrap(),
            version: WorkflowVersion(1),
            fired_by: IgnitionFireKind::Manual,
            at_ms: 5,
        },
        RunEvent::node_started(
            NodeId::new("n1").unwrap(),
            1,
            None,
            "marker-prompt fix the failing build",
            6,
        ),
    ];
    if finished {
        events.push(RunEvent::Finished {
            status: RunStatus::Succeeded,
            at_ms: 9,
        });
    }
    events
}

/// A sealed local store holding one workflow (`w/`, `v/`) and one run
/// (`r/`, `i/` and two events): six rows.
fn with_a_run() -> (tempfile::TempDir, Arc<RocksStore>, WorkflowStore) {
    let (dir, store) = local();
    let workflows = WorkflowStore::for_store(&store);
    workflows.create(&nightly()).unwrap();
    workflows.record(&events(false), 0).unwrap();
    (dir, store, workflows)
}

/// The run's end recorded: its summary changes and one event is added.
fn finish(workflows: &WorkflowStore) {
    workflows.record(&events(true), 2).unwrap();
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, writer: Uuid) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let domain: Arc<dyn Domain> = Arc::new(Workflows::new(Arc::clone(store)));
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(writer)
        .with_domains(vec![domain])
}

/// `writer`'s copied rows of `table`.
async fn copied(db: &TestDb, writer: Uuid, table: Table) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM keyed_rows WHERE writer_id = $1 AND kind = $2")
        .bind(writer)
        .bind(table.code())
        .fetch_one(&db.admin)
        .await
        .unwrap()
}

async fn copied_all(db: &TestDb, writer: Uuid) -> i64 {
    let mut total = 0;
    for table in [
        Table::Workflows,
        Table::WorkflowRuns,
        Table::WorkflowRunEvents,
    ] {
        total += copied(db, writer, table).await;
    }
    total
}

#[tokio::test]
async fn the_first_copy_sends_every_row_once_then_only_what_changed() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store, workflows) = with_a_run();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.rows, first.sent), ("workflows", 6, 6));
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing new, nothing sent"
    );

    finish(&workflows);
    let more = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (more.rows, more.sent, more.deleted),
        (7, 2, 0),
        "the new event and the run's summary"
    );
    assert_eq!(copied(&db, writer, Table::WorkflowRunEvents).await, 3);
    assert_eq!(copied_all(&db, writer).await, 7);
    db.close().await;
}

#[tokio::test]
async fn an_interrupted_copy_lands_nothing_and_resumes_without_repeats() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store, _workflows) = with_a_run();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;

    // The events table, the pass's last, refuses its rows.
    let refuse = format!(
        "ALTER TABLE keyed_rows ADD CONSTRAINT no_run_events CHECK (kind <> {})",
        Table::WorkflowRunEvents.code()
    );
    sqlx::query(&refuse).execute(&db.admin).await.unwrap();
    assert!(sync.sync_domains().await.remove(0).is_err());
    assert_eq!(
        copied_all(&db, writer).await,
        0,
        "a failed pass lands nothing"
    );

    sqlx::query("ALTER TABLE keyed_rows DROP CONSTRAINT no_run_events")
        .execute(&db.admin)
        .await
        .unwrap();
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(resumed.sent, 6);
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(again.sent, 0, "a resumed copy repeats nothing");

    // Rows lost from the copy are sent again, and only those.
    sqlx::query("DELETE FROM keyed_rows WHERE writer_id = $1 AND row_key = ANY($2)")
        .bind(writer)
        .bind(vec![b"i/run-1".to_vec(), b"run-1/0000000000".to_vec()])
        .execute(&db.admin)
        .await
        .unwrap();
    let refill = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((refill.sent, refill.deleted), (2, 0));
    assert_eq!(copied_all(&db, writer).await, 6);
    db.close().await;
}

#[tokio::test]
async fn verify_is_clean_when_matching_or_behind() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store, workflows) = with_a_run();
    let sync = syncing(&db, &store, Uuid::now_v7()).await;
    sync.sync_domains().await.remove(0).unwrap();

    let report = sync.verify_all().await;
    assert!(report.is_clean(), "{report:?}");
    let check = &report.domains[0];
    assert_eq!(check.domain, "workflows");
    assert_eq!((check.finding(), check.matching), (DomainFinding::Match, 6));

    finish(&workflows);
    let behind = sync.verify_all().await;
    let check = &behind.domains[0];
    assert_eq!((check.finding(), check.to_sync), (DomainFinding::Behind, 2));
    assert!(behind.is_clean(), "a copy behind is clean");

    sync.sync_domains().await.remove(0).unwrap();
    let caught_up = &sync.verify_all().await.domains[0];
    assert_eq!(
        (caught_up.finding(), caught_up.matching),
        (DomainFinding::Match, 7)
    );
    db.close().await;
}

#[tokio::test]
async fn a_tampered_row_is_a_mismatch_refuses_primary_and_a_repair_resends_it() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store, _workflows) = with_a_run();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    sqlx::query(
        "UPDATE keyed_rows SET body = overlay(body PLACING '\\x00'::bytea FROM 30 FOR 1) \
         WHERE writer_id = $1 AND kind = $2 AND row_key = $3",
    )
    .bind(writer)
    .bind(Table::WorkflowRunEvents.code())
    .bind(b"run-1/0000000001".to_vec())
    .execute(&db.admin)
    .await
    .unwrap();
    let report = sync.verify_all().await;
    assert!(!report.is_clean());
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let first = check.first_bad.clone().unwrap();
    assert!(first.starts_with("workflow_run_events/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("the workflows copy has 1 bad row(s)"), "{why}");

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
    let (_dir, store, _workflows) = with_a_run();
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
    let local = Workflows::new(Arc::clone(&store)).rows().unwrap();
    assert_eq!(stored.len(), local.len());
    let kinds: Vec<i16> = stored.iter().map(|(kind, _, _)| *kind).collect();
    assert_eq!(kinds, [10, 10, 11, 11, 12, 12]);
    let cipher = store.cipher().unwrap();
    for ((kind, digest, body), row) in stored.iter().zip(&local) {
        assert_eq!(*kind, row.table.code());
        assert_eq!(digest.as_slice(), cipher.digest(&row.plain).as_slice());
        assert_ne!(body, &row.plain);
        let shows = |bytes: &[u8]| bytes.windows(7).any(|w| w == b"marker-");
        assert!(!shows(body), "a body says what it holds");
        assert!(!shows(digest));
    }
    db.close().await;
}

#[tokio::test]
async fn a_deleted_workflow_leaves_the_copy_its_runs_stay_and_local_rows_are_untouched() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store, workflows) = with_a_run();
    let id = WorkflowId::new("nightly").unwrap();
    let state = ScheduleState {
        last_fired_ms: Some(5),
        next_fire_ms: Some(50),
    };
    workflows.set_schedule(&id, state).unwrap();
    let writer = Uuid::now_v7();
    let sync = syncing(&db, &store, writer).await;
    let domain = Workflows::new(Arc::clone(&store));

    let before = domain.rows().unwrap();
    assert_eq!(sync.sync_domains().await.remove(0).unwrap().sent, 7);
    assert_eq!(
        domain.rows().unwrap(),
        before,
        "a pass writes nothing locally"
    );

    assert!(workflows.delete(&id).unwrap());
    let deleted = domain.rows().unwrap();
    let gone = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((gone.sent, gone.deleted), (0, 2), "its w/ and t/ rows");
    assert_eq!(domain.rows().unwrap(), deleted);
    assert_eq!(
        copied(&db, writer, Table::Workflows).await,
        1,
        "its version"
    );
    assert_eq!(copied(&db, writer, Table::WorkflowRuns).await, 2);
    assert_eq!(copied(&db, writer, Table::WorkflowRunEvents).await, 2);
    assert_eq!(
        workflows.runs(&id, None, 10).unwrap().len(),
        1,
        "its run stays locally"
    );
    assert!(sync.verify_all().await.is_clean());
    db.close().await;
}
