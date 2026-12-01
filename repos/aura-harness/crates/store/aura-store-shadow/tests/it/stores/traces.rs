//! The traces' copy against a real local store and a throwaway Postgres:
//! the first copy, a resumed one, verify clean and bad, sealed bodies,
//! record rows deduped against the record, and retention.

use crate::pg::TestDb;
use crate::sync::{commit, local};
use aura_core_types::{AgentId, RecordEntry};
use aura_db::{ensure_personal_org, Uuid};
use aura_store_db::{RocksStore, TraceStore};
use aura_store_shadow::stores::traces::{Traces, TRACE_INDEX, TRACE_RUNS, TRACE_STEPS};
use aura_store_shadow::{Domain, DomainFinding, LocalRow, ShadowSync};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const DAY_MS: u64 = 24 * 60 * 60 * 1000;
/// When the test runs start: late 2027.
const START_MS: u64 = 1_820_000_000_000;
/// Said by every step, so a body in the clear would show it.
const MARKER: &str = "trace-marker-in-the-clear";

/// The fake derivation: what a record row of entry `seq` is.
fn row_of(seq: u64) -> Vec<u8> {
    format!(r#"{{"seq":{seq},"tx_type":"user_prompt"}}"#).into_bytes()
}

#[allow(clippy::unnecessary_wraps)]
fn derive(entry: &RecordEntry) -> Option<Vec<u8>> {
    Some(row_of(entry.seq))
}

fn a_day_in() -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(START_MS + DAY_MS)
}

fn a_hundred_days_in() -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(START_MS + 100 * DAY_MS)
}

/// A run started `day` days after [`START_MS`] by `agent`, with two steps
/// and the record rows `records`: its metadata, scorecard and index row,
/// so 5 rows and one per record row.
fn run(store: &RocksStore, day: u64, tag: &str, agent: AgentId, records: &[Vec<u8>]) -> String {
    let traces = TraceStore::for_store(store);
    let started = START_MS + day * DAY_MS;
    let run = format!("{started:011x}-{tag}");
    let meta = serde_json::json!({ "run_id": run, "started_at_ms": started });
    let meta = serde_json::to_vec(&meta).unwrap();
    traces.put_meta(&run, Some(&agent.to_hex()), &meta).unwrap();
    traces.put_summary(&run, b"{\"score\":1}").unwrap();
    let step = format!("{{\"says\":\"{MARKER}\"}}");
    traces
        .put_steps(&run, [(1, step.as_bytes()), (2, step.as_bytes())])
        .unwrap();
    traces.append_records(&run, records).unwrap();
    run
}

fn traces(store: &Arc<RocksStore>, clock: fn() -> SystemTime) -> Arc<dyn Domain> {
    Arc::new(Traces::new(Arc::clone(store), derive).with_clock(clock))
}

async fn syncing(db: &TestDb, store: &Arc<RocksStore>, domain: Arc<dyn Domain>) -> ShadowSync {
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    ShadowSync::new(Arc::clone(store), db.app.clone(), tenant)
        .unwrap()
        .with_writer(Uuid::now_v7())
        .with_domains(vec![domain])
}

/// The copied rows of the trace tables: kind, key, digest and body.
async fn copied(db: &TestDb) -> Vec<(i16, Vec<u8>, Vec<u8>, Vec<u8>)> {
    sqlx::query_as(
        "SELECT kind, row_key, digest, body FROM keyed_rows WHERE kind = ANY($1) \
         ORDER BY kind, row_key",
    )
    .bind(vec![
        TRACE_RUNS.code(),
        TRACE_STEPS.code(),
        TRACE_INDEX.code(),
    ])
    .fetch_all(&db.admin)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_traces_are_copied_once_and_a_resumed_copy_repeats_nothing() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([1; 32]);
    run(&store, 0, "aaaaaaaa", agent, &[]);
    run(&store, 0, "bbbbbbbb", agent, &[row_of(7)]);
    let sync = syncing(&db, &store, traces(&store, a_day_in)).await;

    let first = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!((first.domain, first.rows, first.sent), ("traces", 11, 11));
    let again = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (again.sent, again.deleted),
        (0, 0),
        "nothing new, nothing sent"
    );
    let check = sync.verify_all().await;
    assert!(check.is_clean(), "{check:?}");
    assert_eq!(check.domains[0].finding(), DomainFinding::Match);
    assert_eq!(check.domains[0].matching, 11);

    // A copy part way: some rows never landed, and a run is new since.
    sqlx::query("DELETE FROM keyed_rows WHERE kind = $1")
        .bind(TRACE_STEPS.code())
        .execute(&db.admin)
        .await
        .unwrap();
    run(&store, 0, "cccccccc", agent, &[]);
    let behind = sync.verify_all().await;
    assert_eq!(behind.domains[0].finding(), DomainFinding::Behind);
    assert!(behind.is_clean(), "a copy behind is clean");
    let resumed = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(
        (resumed.rows, resumed.sent),
        (16, 5 + 5),
        "only what's missing"
    );
    let done = sync.sync_domains().await.remove(0).unwrap();
    assert_eq!(done.sent, 0);
    assert_eq!(copied(&db).await.len(), 16);
    db.close().await;
}

#[tokio::test]
async fn a_tampered_step_is_bad_refuses_primary_and_a_repair_puts_it_right() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let run = run(&store, 0, "aaaaaaaa", AgentId::new([2; 32]), &[]);
    let sync = syncing(&db, &store, traces(&store, a_day_in)).await;
    sync.sync_domains().await.remove(0).unwrap();
    assert!(sync.primary_check().await.is_ok());

    let step = format!("{run}/s/{:020}", 2);
    sqlx::query(
        "UPDATE keyed_rows SET body = set_byte(body, 29, get_byte(body, 29) # 255) \
         WHERE kind = $1 AND row_key = $2",
    )
    .bind(TRACE_STEPS.code())
    .bind(step.as_bytes())
    .execute(&db.admin)
    .await
    .unwrap();
    let report = sync.verify_all().await;
    let check = &report.domains[0];
    assert_eq!((check.finding(), check.bad), (DomainFinding::Bad, 1));
    let first = check.first_bad.clone().unwrap();
    assert!(first.starts_with("trace_steps/"), "{first}");
    let why = sync.primary_check().await.unwrap_err();
    assert!(why.contains("the traces copy has 1 bad row(s)"), "{why}");

    let repaired = sync.repair_domains().await.remove(0).unwrap();
    assert_eq!(repaired.sent, 1);
    assert!(sync.primary_check().await.is_ok());
    db.close().await;
}

#[tokio::test]
async fn bodies_leave_sealed_and_open_to_the_listed_rows() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    run(&store, 0, "aaaaaaaa", AgentId::new([3; 32]), &[row_of(1)]);
    let domain = traces(&store, a_day_in);
    let sync = syncing(&db, &store, Arc::clone(&domain)).await;
    sync.sync_domains().await.remove(0).unwrap();

    let listed: Vec<LocalRow> = domain.rows().unwrap();
    let rows = copied(&db).await;
    assert_eq!(rows.len(), listed.len());
    let cipher = store.cipher().unwrap();
    for (kind, key, digest, body) in &rows {
        assert_eq!(digest.len(), 32);
        let clear = String::from_utf8_lossy(body);
        assert!(!clear.contains(MARKER), "a body left in the clear");
        let local = listed
            .iter()
            .find(|row| row.table.code() == *kind && row.key == *key);
        let local = local.expect("every copied row is a local one");
        assert_eq!(cipher.open(body).unwrap(), local.plain);
    }
    db.close().await;
}

#[tokio::test]
async fn record_rows_equal_to_their_entries_are_copied_as_references() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([4; 32]);
    commit(&store, agent, 2);
    let run = run(&store, 0, "aaaaaaaa", agent, &[row_of(2), row_of(5)]);
    let sync = syncing(&db, &store, traces(&store, a_day_in)).await;
    sync.sync_domains().await.remove(0).unwrap();

    let cipher = store.cipher().unwrap();
    let records: Vec<serde_json::Value> = copied(&db)
        .await
        .into_iter()
        .filter(|(kind, key, ..)| {
            *kind == TRACE_STEPS.code() && key.starts_with(format!("{run}/r/").as_bytes())
        })
        .map(|(.., body)| serde_json::from_slice(&cipher.open(&body).unwrap()).unwrap())
        .collect();
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[0],
        serde_json::json!({ "record_ref": { "agent_id": agent.to_hex(), "seq": 2 } })
    );
    assert_eq!(records[1]["seq"], 5, "no entry 5: copied in full");
    assert!(records[1].get("record_ref").is_none());
    assert!(sync.verify_all().await.is_clean());
    db.close().await;
}

#[tokio::test]
async fn a_run_past_retention_leaves_the_copy_and_stays_local() {
    let Some(db) = TestDb::open().await else {
        return;
    };
    let (_dir, store) = local();
    let agent = AgentId::new([5; 32]);
    let old = run(&store, 0, "aaaaaaaa", agent, &[]);
    run(&store, 50, "bbbbbbbb", agent, &[]);
    let tenant = ensure_personal_org(&db.app, "zos-a").await.unwrap();
    let writer = Uuid::now_v7();
    let at = |clock| {
        ShadowSync::new(Arc::clone(&store), db.app.clone(), tenant)
            .unwrap()
            .with_writer(writer)
            .with_domains(vec![traces(&store, clock)])
    };
    let first = at(a_day_in).sync_domains().await.remove(0).unwrap();
    assert_eq!(first.sent, 10);

    let later = at(a_hundred_days_in);
    let pass = later.sync_domains().await.remove(0).unwrap();
    assert_eq!((pass.rows, pass.sent, pass.deleted), (5, 0, 5));
    let keys: Vec<String> = copied(&db)
        .await
        .into_iter()
        .map(|(_, key, ..)| String::from_utf8_lossy(&key).into_owned())
        .collect();
    assert!(keys.iter().all(|key| !key.contains(&old)), "{keys:?}");
    assert_eq!(keys.len(), 5);
    let local = TraceStore::for_store(&store);
    assert!(local.meta(&old).unwrap().is_some(), "the local run stays");
    assert_eq!(local.steps(&old).unwrap().len(), 2);
    assert_eq!(
        later.verify_all().await.domains[0].finding(),
        DomainFinding::Match
    );
    db.close().await;
}
