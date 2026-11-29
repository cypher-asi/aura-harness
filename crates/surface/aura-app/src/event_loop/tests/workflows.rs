//! The workflow API: workflows kept in the store, every change sent to
//! the UI as a fresh list, refusals answered with `ActionFailed`.

use super::*;
use aura_core_workflows::{WorkflowId, WorkflowVersion};
use aura_ui::events::{SaveRejection, WorkflowRequest as R, WorkflowUpdate as U};

fn updates(commands: &mut mpsc::Receiver<UiCommand>) -> Vec<U> {
    drain(commands)
        .into_iter()
        .filter_map(|(_, command)| match command {
            UiCommand::WorkflowUpdate(update) => Some(update),
            _ => None,
        })
        .collect()
}

async fn ask(state: &mut LoopState<'_>, links: &mpsc::Sender<auth::LinkOutcome>, request: R) {
    handle_ui_event(state, UiEvent::WorkflowRequest(request), links).await;
}

/// The id `Created` named among `sent`.
fn created(sent: &[U]) -> WorkflowId {
    sent.iter()
        .find_map(|update| match update {
            U::Created { id } => Some(id.clone()),
            _ => None,
        })
        .expect("a Created")
}

fn listed(sent: &[U]) -> Vec<(String, bool)> {
    sent.iter()
        .rev()
        .find_map(|update| match update {
            U::SetList(list) => Some(list.iter().map(|w| (w.name.clone(), w.enabled)).collect()),
            _ => None,
        })
        .expect("a SetList")
}

#[tokio::test]
async fn a_new_workflow_is_stored_disabled_and_every_change_resends_the_list() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    ask(
        &mut state,
        &links,
        R::Create {
            name: " Nightly ".into(),
        },
    )
    .await;
    let sent = updates(&mut commands);
    let id = created(&sent);
    assert_eq!(listed(&sent), [("Nightly".to_string(), false)]);

    ask(
        &mut state,
        &links,
        R::Rename {
            id: id.clone(),
            name: "Nightly review".into(),
            description: None,
        },
    )
    .await;
    assert_eq!(
        listed(&updates(&mut commands)),
        [("Nightly review".to_string(), false)]
    );

    ask(&mut state, &links, R::Duplicate(id.clone())).await;
    let names: Vec<String> = listed(&updates(&mut commands))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["Nightly review", "Nightly review copy"]);

    ask(&mut state, &links, R::Delete(id)).await;
    let names: Vec<String> = listed(&updates(&mut commands))
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(names, ["Nightly review copy"]);
}

#[tokio::test]
async fn a_stale_save_is_rejected_with_the_stored_graph() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    ask(
        &mut state,
        &links,
        R::Create {
            name: "Flow".into(),
        },
    )
    .await;
    let id = created(&updates(&mut commands));
    ask(&mut state, &links, R::Open(id.clone())).await;
    let Some(U::SetWorkflow(view)) = updates(&mut commands).into_iter().next() else {
        panic!("no SetWorkflow");
    };
    assert!(
        !view.problems.is_empty(),
        "a lone ignition has no agent yet"
    );
    let graph = view.workflow.graph.clone();

    let save = |base| R::SaveGraph {
        id: id.clone(),
        base_version: WorkflowVersion(base),
        graph: graph.clone(),
    };
    ask(&mut state, &links, save(1)).await;
    let sent = updates(&mut commands);
    assert!(sent.contains(&U::Saved {
        id: id.clone(),
        version: WorkflowVersion(2)
    }));
    ask(&mut state, &links, save(1)).await;
    let sent = updates(&mut commands);
    assert_eq!(
        sent[0],
        U::SaveRejected {
            id: id.clone(),
            reason: SaveRejection::Stale,
            current: WorkflowVersion(2)
        }
    );
    assert!(
        matches!(&sent[1], U::SetWorkflow(stored) if stored.workflow.version == WorkflowVersion(2))
    );
}

#[tokio::test]
async fn a_workflow_that_cant_run_cant_be_enabled_and_runs_wait_for_the_engine() {
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    ask(
        &mut state,
        &links,
        R::Create {
            name: "Flow".into(),
        },
    )
    .await;
    let id = created(&updates(&mut commands));
    ask(
        &mut state,
        &links,
        R::SetEnabled {
            id: id.clone(),
            enabled: true,
        },
    )
    .await;
    assert!(matches!(
        updates(&mut commands).as_slice(),
        [U::ActionFailed { id: Some(refused), .. }] if *refused == id
    ));
    ask(&mut state, &links, R::RunNow { id, payload: None }).await;
    assert!(matches!(
        updates(&mut commands).as_slice(),
        [U::ActionFailed { .. }]
    ));
}

/// ignition -> write -> review, both run here by the first permanent agent.
fn two_steps(definition: &str) -> aura_core_workflows::Graph {
    use aura_core_workflows::{
        AgentNode, Edge, EdgeId, Graph, Ignition, Node, NodeId, NodeKind, Placement, Position,
        Retry, Template,
    };
    let node = |id: &str, kind| Node {
        id: NodeId::new(id).unwrap(),
        label: id.to_string(),
        position: Position::default(),
        kind,
    };
    let agent = |prompt: &str| {
        NodeKind::Agent(AgentNode {
            definition: definition.to_string(),
            instructions: Template(prompt.to_string()),
            placement: Placement::Local,
            model: None,
            timeout_ms: 60_000,
            retry: Retry::default(),
        })
    };
    let edge = |id: &str, from: &str, to: &str| Edge {
        id: EdgeId::new(id).unwrap(),
        from: NodeId::new(from).unwrap(),
        to: NodeId::new(to).unwrap(),
    };
    Graph {
        nodes: vec![
            node("go", NodeKind::Ignition(Ignition::Manual)),
            node("write", agent("Write the {{ignition.topic}} notes")),
            node("review", agent("Review this: {{previous.output}}")),
        ],
        edges: vec![edge("e1", "go", "write"), edge("e2", "write", "review")],
    }
}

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

/// The log of `id`'s newest run, once it has ended.
async fn run_end(state: &LoopState<'_>, id: &WorkflowId) -> aura_core_workflows::RunLog {
    let store = state.hub.workflows.store.clone().unwrap();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Some(run) = store.runs(id, None, 1).unwrap().into_iter().next() {
                if run.status.is_over() {
                    break store.run_log(&run.run_id).unwrap().unwrap();
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the run ends")
}

/// Hand the next node's turn to its agent and run it out; returns the
/// prompt it was given.
async fn run_next_node(
    fixture: &Fixture,
    state: &mut LoopState<'_>,
    notices: &mut tokio::sync::mpsc::UnboundedReceiver<notices::Notice>,
    done: &mut mpsc::Receiver<WorkDone>,
) -> String {
    let notice = tokio::time::timeout(Duration::from_secs(10), notices.recv())
        .await
        .expect("a node's turn")
        .expect("notices open");
    let prompt = notice.prompt.clone();
    let agent = notice.to;
    notices::handle_notice(state, notice).await;
    fixture.gate.add_permits(1);
    while state.hub.is_running(agent) {
        let finished = next_done(done).await;
        handle_work_done(state, finished).await;
    }
    prompt
}

/// A workflow called `name` stored with [`two_steps`]; its id.
async fn saved_two_steps(
    state: &mut LoopState<'_>,
    links: &mpsc::Sender<auth::LinkOutcome>,
    commands: &mut mpsc::Receiver<UiCommand>,
    name: &str,
) -> WorkflowId {
    let definition = subagents::lock(&state.hub.definitions).all()[0]
        .name
        .clone();
    ask(state, links, R::Create { name: name.into() }).await;
    let id = created(&updates(commands));
    let save = R::SaveGraph {
        id: id.clone(),
        base_version: WorkflowVersion(1),
        graph: two_steps(&definition),
    };
    ask(state, links, save).await;
    id
}

#[tokio::test]
async fn a_schedule_missed_while_closed_runs_once_on_reopen_and_records_the_rest() {
    use aura_core_workflows::RunStatus;
    let (fixture, mut commands) = fixture();
    let mut b = borrowed(&fixture);
    let links = b.links.clone();
    let mut state = loop_state(&fixture, &mut b);
    let id = saved_two_steps(&mut state, &links, &mut commands, "Hourly").await;
    let store = state.hub.workflows.store.clone().unwrap();
    let hour = 60 * 60 * 1000;
    make_hourly(&store, &id, hour);
    let session = crate::event_loop::workflows::test_session(&state);
    crate::event_loop::workflows::test_tick(&session, 15 * hour + 20 * 60_000)
        .await
        .unwrap();

    // The catch-up run records its start on its own task.
    let runs = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let runs = store.runs(&id, None, 10).unwrap();
            if runs.len() >= 2 {
                break runs;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the catch-up run starts");
    let kinds: Vec<(aura_core_workflows::IgnitionFireKind, RunStatus)> =
        runs.iter().map(|r| (r.fired_by, r.status)).collect();
    assert!(
        kinds.contains(&(
            aura_core_workflows::IgnitionFireKind::CatchUp,
            RunStatus::Running
        )),
        "{kinds:?}"
    );
    assert!(
        kinds.iter().any(|(_, s)| *s == RunStatus::Missed),
        "{kinds:?}"
    );
    assert_eq!(runs.len(), 2, "one catch-up and one record of the misses");
    assert_eq!(store.schedule(&id).unwrap().next_fire_ms, Some(16 * hour));

    store.edit(&id, 2, |w| w.enabled = false).unwrap();
    crate::event_loop::workflows::test_tick(&session, 16 * hour + 1)
        .await
        .unwrap();
    assert_eq!(
        store.schedule(&id).unwrap().next_fire_ms,
        None,
        "disabling forgets the next fire"
    );
}

/// Make `id` enabled and fire hourly in UTC, due at 10:00, catching up
/// misses within an hour.
fn make_hourly(store: &aura_store_db::workflows::WorkflowStore, id: &WorkflowId, hour: u64) {
    use aura_core_workflows::{CatchUp, Ignition, NodeKind};
    store
        .edit(id, 1, |w| {
            w.enabled = true;
            w.graph.nodes[0].kind = NodeKind::Ignition(Ignition::Schedule {
                cron: "0 * * * *".into(),
                timezone: Some("UTC".into()),
                catch_up: CatchUp::RunOnce { within_ms: hour },
            });
        })
        .unwrap();
    // Due at 10:00, the app opens again at 15:20.
    let state_row = aura_store_db::workflows::ScheduleState {
        last_fired_ms: None,
        next_fire_ms: Some(10 * hour),
    };
    store.set_schedule(id, state_row).unwrap();
}
