use super::*;
use aura_core_workflows::{
    AgentNode, Edge, EdgeId, Graph, Node, NodeId, NodeKind, Placement, Position, Retry, Template,
    WorkflowId, WorkflowVersion,
};

fn on(kind: AppEventKind, filter: EventFilter) -> Workflow {
    let node = |id: &str, kind| Node {
        id: NodeId::new(id).unwrap(),
        label: id.into(),
        position: Position::default(),
        kind,
    };
    Workflow {
        id: WorkflowId::new("wf").unwrap(),
        name: "On it".into(),
        description: String::new(),
        version: WorkflowVersion(1),
        enabled: true,
        graph: Graph {
            nodes: vec![
                node(
                    "go",
                    NodeKind::Ignition(Ignition::AppEvent {
                        event: kind,
                        filter,
                    }),
                ),
                node(
                    "do",
                    NodeKind::Agent(AgentNode {
                        definition: "rust-engineer".into(),
                        instructions: Template("{{ignition.text}}".into()),
                        placement: Placement::Local,
                        model: None,
                        timeout_ms: 60_000,
                        retry: Retry::default(),
                    }),
                ),
            ],
            edges: vec![Edge {
                id: EdgeId::new("e").unwrap(),
                from: NodeId::new("go").unwrap(),
                to: NodeId::new("do").unwrap(),
            }],
        },
        project_id: None,
        created_at_ms: 0,
        updated_at_ms: 0,
    }
}

fn event(
    kind: AppEventKind,
    channel: Option<&str>,
    text: &str,
    workflow: Option<&str>,
) -> AppEvent {
    AppEvent {
        kind,
        channel_id: channel.map(Into::into),
        project_id: None,
        text: text.into(),
        workflow_id: workflow.map(Into::into),
        payload: serde_json::Value::Null,
    }
}

#[test]
fn an_event_ignites_only_enabled_workflows_whose_filter_matches() {
    let filter = EventFilter {
        channel_id: Some("c1".into()),
        contains: Some("deploy".into()),
        ..EventFilter::default()
    };
    let mut workflow = on(AppEventKind::ChannelPost, filter);
    let post = |channel, text| event(AppEventKind::ChannelPost, Some(channel), text, None);
    assert!(ignites(&workflow, &post("c1", "please deploy it")));
    assert!(
        !ignites(&workflow, &post("c2", "please deploy it")),
        "other channel"
    );
    assert!(
        !ignites(&workflow, &post("c1", "hello")),
        "text doesn't match"
    );
    assert!(!ignites(
        &workflow,
        &event(AppEventKind::TurnEnded, Some("c1"), "deploy", None)
    ));
    workflow.enabled = false;
    assert!(
        !ignites(&workflow, &post("c1", "please deploy it")),
        "disabled"
    );
}

#[test]
fn a_workflow_never_starts_on_its_own_run_ending() {
    let workflow = on(AppEventKind::WorkflowRunEnded, EventFilter::default());
    let ended = |id| event(AppEventKind::WorkflowRunEnded, None, "succeeded", Some(id));
    assert!(!ignites(&workflow, &ended("wf")));
    assert!(ignites(&workflow, &ended("other")));
}

#[test]
fn merges_tasks_and_plans_become_their_app_events() {
    let task = aura_ui::events::TaskView {
        id: "t1".into(),
        title: "Fix the parser".into(),
        state: aura_ui::events::TaskState::Completed,
        summary: Some("All escapes round trip".into()),
        ..aura_ui::events::TaskView::default()
    };
    let finished = AppEvent::task_finished(&task);
    assert_eq!(finished.kind, AppEventKind::TaskFinished);
    assert!(finished.text.contains("escapes"));
    assert_eq!(finished.payload["ok"], true);
    let agent = aura_core_types::AgentId::new([3; 32]);
    let plan = AppEvent::plan_written(agent, ".aura/plans/x.plan.md");
    assert_eq!(plan.kind, AppEventKind::PlanWritten);
    let workflow = on(
        AppEventKind::PlanWritten,
        EventFilter {
            contains: Some("plans/x".into()),
            ..EventFilter::default()
        },
    );
    assert!(ignites(&workflow, &plan));
}
