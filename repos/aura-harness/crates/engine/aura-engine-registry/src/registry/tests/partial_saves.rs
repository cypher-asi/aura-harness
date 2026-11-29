//! Saves write only the agent that changed, and a crash mid-save leaves
//! a store the registry loads.

use super::*;
use aura_store_db::agents::RegistryDiff;
use aura_store_db::FaultAt;

/// A registry in `dir` with `count` agents besides the first, saved.
fn with_agents(dir: &Path, launch: &Path, count: usize) -> AgentRegistry {
    let mut registry = open(dir, launch);
    let home = registry.active().project_id.clone().unwrap();
    for _ in 0..count {
        registry.create_in_project(&home).unwrap();
    }
    registry
}

#[test]
fn a_title_change_writes_only_that_agents_row() {
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let mut registry = with_agents(dir.path(), launch.path(), 30);
    let target = registry.file.agents[20].agent_id();
    registry.file.agents[20].title = Some("Parser escapes".to_string());
    let diff = registry.persisted.diff(&registry.file);
    assert_eq!(diff.agents_put.len(), 1, "one row, not all 31");
    assert_eq!(diff.agents_put[0].agent_id, target);
    registry.persist().unwrap();
    drop(registry);
    let reloaded = open(dir.path(), launch.path());
    let title = reloaded.find(target).and_then(|a| a.title.clone());
    assert_eq!(title.as_deref(), Some("Parser escapes"));
}

#[test]
fn a_crash_mid_save_leaves_a_store_that_loads() {
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let registry = with_agents(dir.path(), launch.path(), 5);
    let before = state(&registry);
    let mut snapshot = registry.store().load().unwrap();
    let mut row = snapshot.agents.remove(2);
    row.title = Some("half written".to_string());
    let mut meta = snapshot.meta.clone().unwrap_or_default();
    meta.version += 1;
    let diff = RegistryDiff {
        agents_put: vec![row.clone()],
        meta: Some(meta),
        ..RegistryDiff::default()
    };
    for fault in [FaultAt::BeforeBatchWrite, FaultAt::InsideBatch] {
        assert!(registry.store().apply_with_fault(&diff, fault).is_err());
    }
    drop(registry);
    // Only the agent row of the partial write landed: every agent still
    // loads, in its order, the one changed with its new title.
    let reloaded = open(dir.path(), launch.path());
    let changed = reloaded.find(row.agent_id).unwrap();
    assert_eq!(changed.title.as_deref(), Some("half written"));
    let mut after = state(&reloaded);
    let at = after
        .3
        .iter()
        .position(|a| a.agent_id() == row.agent_id)
        .unwrap();
    after.3[at].title = None;
    assert_eq!(after, before, "nothing else moved");
}

#[test]
fn what_spawned_an_agent_is_kept_across_a_reload() {
    use aura_core_workflows::{NodeId, RunId, WorkflowId};
    let dir = tempfile::tempdir().unwrap();
    let launch = tempfile::tempdir().unwrap();
    let mut registry = open(dir.path(), launch.path());
    let spawned_by = aura_store_db::SpawnedBy::Workflow {
        workflow_id: WorkflowId::new("wf-1").unwrap(),
        run_id: RunId::new("run-1").unwrap(),
        node_id: NodeId::new("review").unwrap(),
    };
    let definition = registry.file.agents[0]
        .definition
        .clone()
        .unwrap_or_else(|| "explore".into());
    let agent = registry
        .create_spawned_instance(&definition, None, "Nightly › Review", spawned_by.clone())
        .unwrap();
    assert_eq!(agent.title.as_deref(), Some("Nightly › Review"));
    drop(registry);
    let reloaded = open(dir.path(), launch.path());
    let found = reloaded.find(agent.agent_id()).unwrap();
    assert_eq!(found.spawned_by.as_ref(), Some(&spawned_by));
}
