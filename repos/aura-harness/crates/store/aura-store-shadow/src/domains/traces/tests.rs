//! [`Traces`] against a sealed local store, with a fake record-row
//! derivation and a fixed clock.

use super::dedupe::{reference_body, Dedupe};
use super::*;
use aura_core_types::{RecordEntry, Transaction, TransactionType};
use aura_store_db::{SealCipher, TraceStore, WriteStore as _};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::UNIX_EPOCH;

const DAY_MS: u64 = 24 * 60 * 60 * 1000;

fn sealed() -> (tempfile::TempDir, Arc<RocksStore>) {
    let dir = tempfile::tempdir().unwrap();
    let cipher = Arc::new(SealCipher::new(&[9; 32]));
    let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
    (dir, Arc::new(store))
}

/// What the fake derivation makes of entry `seq`.
fn row_of(seq: u64) -> Vec<u8> {
    format!(r#"{{"seq":{seq},"tx_type":"user_prompt"}}"#).into_bytes()
}

#[allow(clippy::unnecessary_wraps)]
fn derive(entry: &RecordEntry) -> Option<Vec<u8>> {
    Some(row_of(entry.seq))
}

fn day_200() -> SystemTime {
    UNIX_EPOCH + Duration::from_millis(200 * DAY_MS)
}

fn commit(store: &RocksStore, agent: AgentId, seq: u64) {
    let tx = Transaction::new_chained(agent, TransactionType::UserPrompt, b"hi".to_vec(), None);
    let entry = RecordEntry::builder(seq, tx).build();
    store.append_entry_direct(agent, seq, &entry).unwrap();
}

/// A run started on `day`, owned by `owner`, with one step and the
/// record rows `records`.
fn run(traces: &TraceStore, day: u64, owner: &str, records: &[Vec<u8>]) -> String {
    let run = format!("{:011x}-1a2b3c4d", day * DAY_MS);
    let meta = serde_json::json!({ "run_id": run, "started_at_ms": day * DAY_MS });
    traces
        .put_meta(&run, Some(owner), &serde_json::to_vec(&meta).unwrap())
        .unwrap();
    traces.put_summary(&run, b"{}").unwrap();
    traces.put_steps(&run, [(1, &b"{\"step\":1}"[..])]).unwrap();
    traces.append_records(&run, records).unwrap();
    run
}

fn listed(rows: &[LocalRow], table: Table) -> Vec<String> {
    rows.iter()
        .filter(|row| row.table == table)
        .map(|row| String::from_utf8_lossy(&row.key).into_owned())
        .collect()
}

#[test]
fn every_family_is_listed_and_a_run_past_retention_is_left_out_of_the_copy_only() {
    let (_dir, store) = sealed();
    let traces = TraceStore::for_store(&store);
    let agent = AgentId::new([3; 32]);
    let young = run(&traces, 150, &agent.to_hex(), &[]);
    let old = run(&traces, 100, &agent.to_hex(), &[]);
    traces.put_meta("eval-run", Some("eval"), b"{}").unwrap();
    let domain = Traces::new(Arc::clone(&store), derive).with_clock(day_200);

    let rows = domain.rows().unwrap();
    let runs = listed(&rows, Table::TraceRuns);
    assert_eq!(
        runs,
        [
            format!("meta/{young}"),
            "meta/eval-run".to_string(),
            format!("summary/{young}"),
        ]
    );
    let steps = listed(&rows, Table::TraceSteps);
    assert_eq!(steps, [format!("{young}/s/{:020}", 1)]);
    let index = listed(&rows, Table::TraceIndex);
    assert_eq!(
        index,
        [
            format!("{}/{young}", agent.to_hex()),
            "eval/eval-run".to_string()
        ]
    );
    assert!(rows
        .iter()
        .all(|row| !String::from_utf8_lossy(&row.key).contains(&old)));
    assert!(traces.meta(&old).unwrap().is_some(), "the local run stays");
    assert_eq!(traces.steps(&old).unwrap().len(), 1);

    let longer = Traces::new(Arc::clone(&store), derive)
        .with_clock(day_200)
        .with_retention(Duration::from_millis(150 * DAY_MS));
    assert!(listed(&longer.rows().unwrap(), Table::TraceRuns).contains(&format!("meta/{old}")));
}

#[test]
fn a_record_row_equal_to_its_entry_is_a_reference_and_any_other_is_copied_in_full() {
    let (_dir, store) = sealed();
    let traces = TraceStore::for_store(&store);
    let agent = AgentId::new([4; 32]);
    commit(&store, agent, 1);
    commit(&store, agent, 2);
    let differs = br#"{"seq":2,"tx_type":"tool_result"}"#.to_vec();
    let no_entry = row_of(9);
    let run = run(
        &traces,
        150,
        &agent.to_hex(),
        &[row_of(1), differs.clone(), no_entry.clone()],
    );
    let unowned = format!("{:011x}-99999999", 150 * DAY_MS);
    traces.append_records(&unowned, &[row_of(1)]).unwrap();
    let domain = Traces::new(Arc::clone(&store), derive).with_clock(day_200);

    let rows = domain.rows().unwrap();
    let records: Vec<&[u8]> = rows
        .iter()
        .filter(|row| step_key(&row.key).is_some_and(|(of, record)| of == run && record))
        .map(|row| row.plain.as_slice())
        .collect();
    assert_eq!(
        records,
        [&reference_body(agent, 1)[..], &differs[..], &no_entry[..]]
    );
    let reference: serde_json::Value = serde_json::from_slice(records[0]).unwrap();
    assert_eq!(reference["record_ref"]["agent_id"], agent.to_hex());
    assert_eq!(reference["record_ref"]["seq"], 1);
    let other = rows
        .iter()
        .find(|row| step_key(&row.key).is_some_and(|(of, _)| of == unowned))
        .unwrap();
    assert_eq!(other.plain, row_of(1), "a run with no owner isn't deduped");
    assert_eq!(domain.rows().unwrap(), rows, "a second listing is the same");
}

static DERIVED: AtomicUsize = AtomicUsize::new(0);

#[allow(clippy::unnecessary_wraps)]
fn counted(entry: &RecordEntry) -> Option<Vec<u8>> {
    DERIVED.fetch_add(1, Ordering::SeqCst);
    Some(row_of(entry.seq))
}

#[test]
fn the_cache_spares_a_record_read_but_changed_bytes_are_decided_again() {
    let (_dir, store) = sealed();
    let agent = AgentId::new([5; 32]);
    commit(&store, agent, 1);
    let dedupe = Dedupe::new(counted);
    let key = b"run/r/00000000000000000001";

    let mut first = dedupe.pass(&store);
    assert_eq!(
        first.listed(key, row_of(1), &[agent]).unwrap(),
        reference_body(agent, 1)
    );
    first.finish();
    assert_eq!(DERIVED.load(Ordering::SeqCst), 1);

    let mut hit = dedupe.pass(&store);
    assert_eq!(
        hit.listed(key, row_of(1), &[agent]).unwrap(),
        reference_body(agent, 1)
    );
    hit.finish();
    assert_eq!(DERIVED.load(Ordering::SeqCst), 1, "a hit derives nothing");

    let changed = br#"{"seq":1,"tx_type":"other"}"#.to_vec();
    let mut again = dedupe.pass(&store);
    assert_eq!(
        again.listed(key, changed.clone(), &[agent]).unwrap(),
        changed
    );
    again.finish();
    assert_eq!(DERIVED.load(Ordering::SeqCst), 2);
}

#[test]
fn keys_that_dont_parse_are_kept_as_they_are() {
    let (_dir, store) = sealed();
    let db = store.db_handle();
    let steps = db.cf_handle(cf::TRACE_STEPS).unwrap();
    let sealed = store.cipher().unwrap().seal(b"odd").unwrap();
    db.put_cf(&steps, b"odd-key", sealed).unwrap();
    let rows = Traces::new(Arc::clone(&store), derive)
        .with_clock(day_200)
        .rows()
        .unwrap();
    assert_eq!(
        rows,
        [row(Table::TraceSteps, b"odd-key".to_vec(), b"odd".to_vec())]
    );
}
