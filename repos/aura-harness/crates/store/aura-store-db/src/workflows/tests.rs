//! The workflow store: definitions, versions, runs, history and pruning.

use super::*;
use crate::RocksStore;
use aura_core_workflows::{
    Graph, IgnitionFireKind, RunEvent, RunId, RunStatus, Workflow, WorkflowId, WorkflowVersion,
};
use tempfile::TempDir;

fn stores() -> Vec<(&'static str, WorkflowStore, TempDir)> {
    [false, true]
        .into_iter()
        .map(|sealed| {
            let dir = TempDir::new().unwrap();
            let store = if sealed {
                let cipher = std::sync::Arc::new(crate::seal::SealCipher::new(&[7u8; 32]));
                RocksStore::open_sealed(dir.path(), false, Some(cipher)).unwrap()
            } else {
                RocksStore::open(dir.path(), false).unwrap()
            };
            let mode = if sealed { "sealed" } else { "plain" };
            (mode, WorkflowStore::for_store(&store), dir)
        })
        .collect()
}

fn workflow(id: &str, name: &str) -> Workflow {
    Workflow {
        id: WorkflowId::new(id).unwrap(),
        name: name.to_string(),
        description: String::new(),
        version: WorkflowVersion(1),
        enabled: false,
        graph: Graph::default(),
        project_id: None,
        created_at_ms: 1,
        updated_at_ms: 1,
    }
}

fn started(workflow: &WorkflowId, run: &str, at_ms: u64) -> RunEvent {
    RunEvent::Started {
        run_id: RunId::new(run).unwrap(),
        workflow_id: workflow.clone(),
        version: WorkflowVersion(1),
        fired_by: IgnitionFireKind::Manual,
        at_ms,
    }
}

#[test]
fn workflows_round_trip_sorted_by_name_in_both_modes() {
    for (mode, store, _dir) in stores() {
        store.create(&workflow("b", "beta")).unwrap();
        store.create(&workflow("a", "Alpha")).unwrap();
        let names: Vec<String> = store.list().unwrap().into_iter().map(|w| w.name).collect();
        assert_eq!(names, ["Alpha", "beta"], "{mode}");
        let id = WorkflowId::new("a").unwrap();
        assert_eq!(store.get(&id).unwrap().unwrap().name, "Alpha", "{mode}");
    }
}

#[test]
fn a_save_on_a_stale_version_is_refused_and_each_version_is_kept() {
    let (_, store, _dir) = stores().remove(1);
    store.create(&workflow("a", "A")).unwrap();
    let id = WorkflowId::new("a").unwrap();
    let saved = store
        .save_graph(&id, WorkflowVersion(1), Graph::default(), 5)
        .unwrap();
    assert_eq!(saved.version, WorkflowVersion(2));
    assert_eq!(saved.updated_at_ms, 5);
    let stale = store.save_graph(&id, WorkflowVersion(1), Graph::default(), 6);
    assert!(matches!(
        stale,
        Err(SaveError::Stale { current }) if current == WorkflowVersion(2)
    ));
    assert!(store.at_version(&id, WorkflowVersion(1)).unwrap().is_some());
    let missing = WorkflowId::new("x").unwrap();
    assert!(matches!(
        store.edit(&missing, 7, |w| w.enabled = true),
        Err(SaveError::Missing)
    ));
}

#[test]
fn deleting_a_workflow_keeps_its_runs() {
    let (_, store, _dir) = stores().remove(0);
    let wf = workflow("a", "A");
    store.create(&wf).unwrap();
    store.record(&[started(&wf.id, "r1", 10)], 0).unwrap();
    assert!(store.delete(&wf.id).unwrap());
    assert!(store.get(&wf.id).unwrap().is_none());
    assert_eq!(store.runs(&wf.id, None, 10).unwrap().len(), 1);
    assert!(!store.delete(&wf.id).unwrap());
}

#[test]
fn a_runs_summary_is_its_events_folded_and_survives_a_reopen() {
    let dir = TempDir::new().unwrap();
    let id = WorkflowId::new("a").unwrap();
    let run = RunId::new("r1").unwrap();
    let mut events = vec![started(&id, "r1", 10)];
    {
        let store = WorkflowStore::for_store(&RocksStore::open(dir.path(), false).unwrap());
        store.record(&events, 0).unwrap();
        assert_eq!(store.running().unwrap().len(), 1);
        events.push(RunEvent::Finished {
            status: RunStatus::Succeeded,
            at_ms: 20,
        });
        store.record(&events, 1).unwrap();
    }
    let store = WorkflowStore::for_store(&RocksStore::open(dir.path(), false).unwrap());
    assert_eq!(store.events(&run).unwrap(), events, "replays the same");
    let log = store.run_log(&run).unwrap().unwrap();
    assert_eq!(log.run.status, RunStatus::Succeeded);
    assert_eq!(store.runs(&id, None, 5).unwrap(), [log.run]);
    assert!(store.running().unwrap().is_empty());
}

#[test]
fn history_pages_newest_first_and_prunes_past_the_cap() {
    let (_, store, _dir) = stores().remove(0);
    let id = WorkflowId::new("a").unwrap();
    for at in 0..(MAX_RUNS_KEPT as u64 + 3) {
        store
            .record(&[started(&id, &format!("r{at}"), at)], 0)
            .unwrap();
    }
    let all = store.runs(&id, None, usize::MAX).unwrap();
    assert_eq!(all.len(), MAX_RUNS_KEPT);
    assert_eq!(
        all[0].started_at_ms,
        MAX_RUNS_KEPT as u64 + 2,
        "newest first"
    );
    let older = store.runs(&id, Some(100), 2).unwrap();
    let starts: Vec<u64> = older.iter().map(|r| r.started_at_ms).collect();
    assert_eq!(starts, [99, 98]);
    assert!(
        store.events(&RunId::new("r0").unwrap()).unwrap().is_empty(),
        "pruned with events"
    );
}

#[test]
fn a_webhook_keeps_its_secrets_hash_under_its_hook() {
    let (_, store, _dir) = stores().remove(1);
    let id = WorkflowId::new("a").unwrap();
    assert!(store.hook("h1").unwrap().is_none());
    store.set_hook("h1", &id, "ab".repeat(32)).unwrap();
    let record = store.hook("h1").unwrap().unwrap();
    assert_eq!((record.workflow_id, record.secret_hash.len()), (id, 64));
}
