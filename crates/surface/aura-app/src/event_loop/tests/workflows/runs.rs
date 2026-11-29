//! Runs: each node a real agent, cloud nodes refused.

use super::*;

#[tokio::test]
async fn a_run_starts_each_node_as_a_real_agent_and_feeds_it_the_last_output() {
    let (fixture, mut commands) = fixture();
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut done = std::mem::replace(&mut b.done, mpsc::channel(1).1);
    let mut state = loop_state(&fixture, &mut b);
    let id = saved_two_steps(&mut state, &links, &mut commands, "Notes").await;
    let payload = Some(serde_json::json!({ "topic": "parser" }));
    ask(
        &mut state,
        &links,
        R::RunNow {
            id: id.clone(),
            payload,
        },
    )
    .await;

    let mut prompts = Vec::new();
    for _ in 0..2 {
        prompts.push(run_next_node(&fixture, &mut state, &mut notices, &mut done).await);
    }
    assert_eq!(
        prompts[0], "Write the parser notes",
        "no marker in the prompt"
    );
    assert_eq!(prompts[1], "Review this: Done.");

    let log = run_end(&state, &id).await;
    assert_eq!(log.run.status, aura_core_workflows::RunStatus::Succeeded);
    assert!(log
        .steps
        .iter()
        .all(|s| s.agent.is_some() && s.output_summary == "Done."));
    assert_provenance(&state, &log);
    assert!(
        log.steps.iter().all(|s| s.record_seqs.is_some()),
        "each step links to its turn in its agent's record"
    );
    let sent = updates(&mut commands);
    assert!(
        sent.iter().any(|u| matches!(u, U::StepChanged { .. })),
        "live steps"
    );
}

/// A workflow `name` whose two nodes run in the cloud, run by hand; its id.
async fn cloud_run(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    commands: &mut mpsc::Receiver<UiCommand>,
    name: &str,
) -> WorkflowId {
    let id = saved_two_steps(state, links, commands, name).await;
    let store = state.hub.workflows.store.clone().unwrap();
    store
        .edit(&id, 1, |w| {
            for node in &mut w.graph.nodes {
                if let aura_core_workflows::NodeKind::Agent(agent) = &mut node.kind {
                    agent.placement = aura_core_workflows::Placement::Cloud;
                }
            }
        })
        .unwrap();
    ask(
        state,
        links,
        R::RunNow {
            id: id.clone(),
            payload: None,
        },
    )
    .await;
    id
}

#[tokio::test]
async fn a_cloud_node_that_cant_get_a_machine_fails_and_never_runs_here() {
    let (fixture, mut commands) = fixture();
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let id = cloud_run(&mut state, &links, &mut commands, "Cloudy").await;
    let notice = tokio::time::timeout(Duration::from_secs(10), notices.recv())
        .await
        .unwrap()
        .unwrap();
    let agent = notice.to;
    assert!(
        subagents::lock(&state.hub.cloud_members).contains(&agent),
        "a cloud member"
    );
    notices::handle_notice(&mut state, notice).await;
    assert!(!state.hub.is_working(agent), "its turn doesn't run here");
    let log = run_end(&state, &id).await;
    assert_eq!(log.run.status, aura_core_workflows::RunStatus::Failed);
    let error = log.steps[0].error.as_deref().unwrap_or_default();
    assert!(
        error.contains("Could not start on a cloud machine"),
        "{error}"
    );
}

#[tokio::test]
async fn a_cloud_nodes_reply_comes_back_from_its_cloud_turn() {
    let (fixture, mut commands) = fixture();
    let mut notices = fixture.hub.take_notices();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let id = cloud_run(&mut state, &links, &mut commands, "Cloudy").await;
    for reply in ["Notes written in the cloud.", "Reviewed."] {
        let notice = tokio::time::timeout(Duration::from_secs(10), notices.recv())
            .await
            .unwrap()
            .unwrap();
        // The cloud turn the notice became ends, as `cloud::handle_ended` hears it.
        let mut used_a_tool = aura_model::Message::assistant("Reading the code.");
        used_a_tool.content.push(aura_model::ContentBlock::tool_use(
            "t1",
            "read_file",
            serde_json::json!({ "path": "src/lib.rs" }),
        ));
        let messages = [used_a_tool, aura_model::Message::assistant(reply)];
        crate::event_loop::workflows::cloud_turn_ended(&state, notice.to, None, &messages);
    }
    let log = run_end(&state, &id).await;
    assert_eq!(log.run.status, aura_core_workflows::RunStatus::Succeeded);
    let outputs: Vec<&str> = log
        .steps
        .iter()
        .map(|s| s.output_summary.as_str())
        .collect();
    assert_eq!(outputs, ["Notes written in the cloud.", "Reviewed."]);
    assert!(
        log.steps.iter().all(|s| s.tool_calls == 1),
        "tool calls counted per step"
    );
}

/// Each step's agent says, on its registry row and its agent row, which
/// workflow, run and node started it.
fn assert_provenance(state: &LoopState<'_>, log: &aura_core_workflows::RunLog) {
    for step in &log.steps {
        let agent = AgentId::from_hex(&step.agent.as_ref().unwrap().id).unwrap();
        let expected = aura_store_db::SpawnedBy::Workflow {
            workflow_id: log.run.workflow_id.clone(),
            run_id: log.run.run_id.clone(),
            node_id: step.node.clone(),
        };
        let registered = subagents::lock(&state.hub.registry)
            .find(agent)
            .cloned()
            .unwrap();
        assert_eq!(registered.spawned_by, Some(expected));
        let rows = crate::record_loader::agent_summaries(
            &subagents::lock(&state.hub.registry),
            state.hub.factory.store.as_ref(),
            state.active,
            &std::collections::HashSet::new(),
        );
        let row = rows.iter().find(|r| r.id == agent.to_hex()).unwrap();
        assert!(matches!(
            &row.spawned_by,
            Some(aura_ui::events::SpawnedByView::Workflow { node_id, .. }) if *node_id == step.node.to_string()
        ));
    }
}
