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
    assert!(
        prompts[0].contains("<workflow name=\"Notes\""),
        "{}",
        prompts[0]
    );
    assert!(
        prompts[0].ends_with("Write the parser notes"),
        "{}",
        prompts[0]
    );
    assert!(prompts[1].ends_with("Review this: Done."), "{}", prompts[1]);

    let log = run_end(&state, &id).await;
    assert_eq!(log.run.status, aura_core_workflows::RunStatus::Succeeded);
    assert!(log
        .steps
        .iter()
        .all(|s| s.agent.is_some() && s.output_summary == "Done."));
    let sent = updates(&mut commands);
    assert!(
        sent.iter().any(|u| matches!(u, U::StepChanged { .. })),
        "live steps"
    );
}

#[tokio::test]
async fn a_cloud_node_fails_its_run_instead_of_running_here() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let definition = subagents::lock(&state.hub.definitions).all()[0]
        .name
        .clone();
    ask(
        &mut state,
        &links,
        R::Create {
            name: "Cloudy".into(),
        },
    )
    .await;
    let id = created(&updates(&mut commands));
    let mut graph = two_steps(&definition);
    if let aura_core_workflows::NodeKind::Agent(agent) = &mut graph.nodes[1].kind {
        agent.placement = aura_core_workflows::Placement::Cloud;
    }
    let save = R::SaveGraph {
        id: id.clone(),
        base_version: WorkflowVersion(1),
        graph,
    };
    ask(&mut state, &links, save).await;
    ask(
        &mut state,
        &links,
        R::RunNow {
            id: id.clone(),
            payload: None,
        },
    )
    .await;
    let log = run_end(&state, &id).await;
    assert_eq!(log.run.status, aura_core_workflows::RunStatus::Failed);
    let error = log.steps[0].error.as_deref().unwrap_or_default();
    assert!(error.contains("Cloud placement"), "{error}");
}
