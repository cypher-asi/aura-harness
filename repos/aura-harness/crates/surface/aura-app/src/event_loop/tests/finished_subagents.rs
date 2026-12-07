//! `task` sub-agents are archived once their final report reached their
//! parent: locally as the call hands its result back, on a cloud machine
//! only when its node says so. New work for one calls the archive off,
//! and the parent and its permanent agent stay.

use super::finished_members::run_out;
use super::*;
use crate::event_loop::agents::retry_finished;
use crate::event_loop::subagents::lock;
use aura_core_types::{SubagentDispatchRequest, SubagentExit};

fn task(parent: AgentId, kind: &str, prompt: &str) -> SubagentDispatchRequest {
    serde_json::from_value(serde_json::json!({
        "parent_agent_id": parent,
        "subagent_type": kind,
        "prompt": prompt,
        "parent_permissions": aura_core_types::AgentPermissions::full_access(),
        "user_tool_defaults": aura_core_types::UserToolDefaults::default(),
    }))
    .unwrap()
}

/// Run a `reviewer` task for `parent` to its end; returns its instance.
async fn reviewed(fixture: &Fixture, parent: AgentId) -> AgentId {
    let result = fixture
        .dispatcher
        .dispatch(task(parent, "reviewer", "Review the diff"))
        .await
        .unwrap();
    assert!(matches!(result.exit, SubagentExit::Completed), "{result:?}");
    result.child_agent_id.unwrap()
}

fn archived(state: &LoopState<'_>, agent: AgentId) -> bool {
    lock(&state.hub.registry).find(agent).unwrap().archived
}

#[tokio::test]
async fn a_sub_agent_is_archived_once_its_report_reached_its_parent() {
    let (fixture, _commands) = fixture();
    let parent = fixture.first;
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);

    let child = reviewed(&fixture, parent).await;
    // What the loop does as the spawn's end wakes it.
    state.park_finished_spawns().await;
    retry_finished(&mut state).await;

    assert!(archived(&state, child), "its report reached its parent");
    assert!(!archived(&state, parent), "the parent stays");
    assert!(
        lock(&state.hub.definitions).get("reviewer").is_some(),
        "its permanent agent stays"
    );
    assert!(state.hub.factory_flows.pending_finished().is_empty());
}

#[tokio::test]
async fn new_work_for_a_reported_sub_agent_calls_its_archive_off() {
    let (fixture, _commands) = fixture();
    let parent = fixture.first;
    let mut b = borrowed(&fixture);
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);

    let child = reviewed(&fixture, parent).await;
    state.park_finished_spawns().await;
    let more = delivery::prompt_work(SteerSource::User, "One more look".into(), false);
    delivery::submit(&mut state, child, more).await;
    run_out(&mut state, &mut done, child).await;
    retry_finished(&mut state).await;

    assert!(!archived(&state, child), "it was given more work");
    assert!(state.hub.factory_flows.pending_finished().is_empty());
}

#[tokio::test]
async fn a_cloud_spawn_is_archived_on_its_nodes_word_only() {
    let (fixture, _commands) = fixture();
    let parent = fixture.first;
    let zns = lock_registry_agent(&fixture, parent).zns_id;
    let child = lock(&fixture.hub.registry)
        .create_instance("reviewer", Some(zns))
        .unwrap()
        .agent_id();
    let mut b = borrowed(&fixture);
    let mut state = loop_state(&fixture, &mut b);

    lock(&state.hub.machine_working).insert(child);
    retry_finished(&mut state).await;
    lock(&state.hub.machine_working).remove(&child);
    retry_finished(&mut state).await;
    assert!(
        !archived(&state, child),
        "stopping work on its machine is not done"
    );

    // The node's `SpawnsDone`, as the HOST publisher takes it in.
    assert!(crate::event_loop::cloud::spawns::report_done(
        &state.hub,
        &[child]
    ));
    retry_finished(&mut state).await;
    assert!(archived(&state, child), "its node said it is done");
    assert!(!archived(&state, parent));
}
