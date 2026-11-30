use super::*;
use aura_core_workflows::{
    Graph, IgnitionFireKind, NodeId, RunEvent, RunId, RunStatus, RunSummary, Workflow, WorkflowId,
    WorkflowVersion,
};
use aura_store_db::workflows::WorkflowStore;
use aura_store_db::SealCipher;
use tempfile::TempDir;

fn sealed() -> (TempDir, Arc<RocksStore>) {
    let dir = TempDir::new().unwrap();
    let cipher = Arc::new(SealCipher::new(&[3; 32]));
    let store = RocksStore::open_sealed(dir.path().join("db"), false, Some(cipher)).unwrap();
    (dir, Arc::new(store))
}

fn nightly() -> Workflow {
    Workflow {
        id: WorkflowId::new("nightly").unwrap(),
        name: "Nightly".to_string(),
        description: String::new(),
        version: WorkflowVersion(1),
        enabled: false,
        graph: Graph::default(),
        project_id: None,
        created_at_ms: 1,
        updated_at_ms: 1,
    }
}

fn run_events() -> Vec<RunEvent> {
    vec![
        RunEvent::Started {
            run_id: RunId::new("run-1").unwrap(),
            workflow_id: WorkflowId::new("nightly").unwrap(),
            version: WorkflowVersion(1),
            fired_by: IgnitionFireKind::Manual,
            at_ms: 5,
        },
        RunEvent::node_started(NodeId::new("n1").unwrap(), 1, None, "build it", 6),
    ]
}

/// A store with one workflow and one run of two events.
fn with_a_run() -> (TempDir, Arc<RocksStore>) {
    let (dir, store) = sealed();
    let workflows = WorkflowStore::for_store(&store);
    workflows.create(&nightly()).unwrap();
    workflows.record(&run_events(), 0).unwrap();
    (dir, store)
}

fn keys_of(rows: &[LocalRow], table: Table) -> Vec<String> {
    rows.iter()
        .filter(|row| row.table == table)
        .map(|row| String::from_utf8(row.key.clone()).unwrap())
        .collect()
}

fn plain_of<'a>(rows: &'a [LocalRow], key: &str) -> &'a [u8] {
    &rows
        .iter()
        .find(|row| row.key == key.as_bytes())
        .unwrap()
        .plain
}

#[test]
fn each_family_is_listed_under_its_stored_keys() {
    let (_dir, store) = with_a_run();
    let rows = Workflows::new(store).rows().unwrap();
    assert_eq!(
        keys_of(&rows, Table::Workflows),
        ["v/nightly/0000000001", "w/nightly"]
    );
    assert_eq!(
        keys_of(&rows, Table::WorkflowRuns),
        ["i/run-1", "r/nightly/00000000000000000005/run-1"]
    );
    assert_eq!(
        keys_of(&rows, Table::WorkflowRunEvents),
        ["run-1/0000000000", "run-1/0000000001"]
    );
}

#[test]
fn values_are_listed_opened_as_stored() {
    let (_dir, store) = with_a_run();
    let rows = Workflows::new(store).rows().unwrap();
    let workflow: Workflow = serde_json::from_slice(plain_of(&rows, "w/nightly")).unwrap();
    assert_eq!(workflow, nightly());
    let run: RunSummary =
        serde_json::from_slice(plain_of(&rows, "r/nightly/00000000000000000005/run-1")).unwrap();
    assert_eq!(
        (run.run_id.as_str(), run.status),
        ("run-1", RunStatus::Running)
    );
    let event: RunEvent = serde_json::from_slice(plain_of(&rows, "run-1/0000000001")).unwrap();
    assert_eq!(event, run_events()[1]);
}

#[test]
fn an_empty_store_lists_nothing() {
    let (_dir, store) = sealed();
    assert!(Workflows::new(store).rows().unwrap().is_empty());
}

#[test]
fn a_secondary_lists_the_same_rows() {
    let (dir, store) = with_a_run();
    let scratch = TempDir::new().unwrap();
    let cipher = store.cipher().cloned();
    let secondary =
        RocksStore::open_secondary(dir.path().join("db"), scratch.path(), cipher).unwrap();
    let ours = Workflows::new(store).rows().unwrap();
    let theirs = Workflows::new(Arc::new(secondary)).rows().unwrap();
    assert_eq!(ours, theirs);
}

#[test]
fn a_row_over_the_cap_is_refused_by_table_and_key() {
    let cases = [(9, 10, true), (10, 10, true), (11, 10, false)];
    for (len, limit, passes) in cases {
        let checked = check_size(Table::WorkflowRunEvents, b"run-1/0000000003", len, limit);
        assert_eq!(checked.is_ok(), passes, "{len} of {limit}");
        if let Err(why) = checked {
            assert!(
                why.starts_with("workflow_run_events/run-1/0000000003 is 11 bytes"),
                "{why}"
            );
        }
    }
}

#[test]
fn the_tables_are_its_families_tables() {
    let tables: Vec<Table> = FAMILIES.iter().map(|&(_, table)| table).collect();
    assert_eq!(tables, TABLES);
    assert_eq!(MAX_ROW_BYTES, 8 * 1024 * 1024);
}
