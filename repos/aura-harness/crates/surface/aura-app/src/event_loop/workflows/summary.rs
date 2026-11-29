//! A workflow as the list shows it, and the one opened to edit.

use aura_core_workflows::{
    AppEventKind, Graph, GraphProblem, Ignition, NodeKind, Position, RunSummary, Workflow,
};
use aura_store_db::workflows::ScheduleState;
use aura_ui::events::{IgnitionKind, IgnitionSummary, WorkflowDetail, WorkflowSummary};

/// The graph of a new workflow: its manual ignition, alone.
pub(super) fn new_graph() -> Result<Graph, aura_core_workflows::IdError> {
    let id = aura_core_workflows::NodeId::new("ignition")?;
    Ok(Graph {
        nodes: vec![aura_core_workflows::Node {
            id,
            label: "Start".to_string(),
            position: Position { x: 2.0, y: 2.0 },
            kind: NodeKind::Ignition(Ignition::Manual),
        }],
        edges: Vec::new(),
    })
}

/// `workflow`'s ignition, if its graph has one.
pub(super) fn ignition(workflow: &Workflow) -> Option<&Ignition> {
    workflow
        .graph
        .nodes
        .iter()
        .find_map(|node| match &node.kind {
            NodeKind::Ignition(ignition) => Some(ignition),
            NodeKind::Agent(_) => None,
        })
}

/// `workflow` as the list shows it.
pub(super) fn summary(
    workflow: &Workflow,
    last_run: Option<RunSummary>,
    schedule: ScheduleState,
) -> WorkflowSummary {
    let ignition = ignition(workflow).map_or_else(
        || IgnitionSummary {
            kind: IgnitionKind::Manual,
            label: "No ignition".to_string(),
        },
        |ignition| IgnitionSummary {
            kind: IgnitionKind::of(ignition),
            label: label(ignition),
        },
    );
    let nodes = workflow
        .graph
        .nodes
        .iter()
        .filter(|node| matches!(node.kind, NodeKind::Agent(_)))
        .count();
    WorkflowSummary {
        id: workflow.id.clone(),
        name: workflow.name.clone(),
        description: workflow.description.clone(),
        enabled: workflow.enabled,
        ignition,
        nodes,
        last_run,
        next_fire_at_ms: schedule.next_fire_ms.filter(|_| workflow.enabled),
    }
}

/// `ignition` in a few words.
fn label(ignition: &Ignition) -> String {
    match ignition {
        Ignition::Schedule { cron, .. } => format!("cron {cron}"),
        Ignition::Webhook { .. } => "Webhook".to_string(),
        Ignition::AppEvent { event, .. } => format!("On {}", event_name(*event)),
        Ignition::Manual => "Run by hand".to_string(),
    }
}

const fn event_name(event: AppEventKind) -> &'static str {
    match event {
        AppEventKind::ChannelPost => "channel post",
        AppEventKind::MergeLanded => "merge landed",
        AppEventKind::MergeFailed => "merge failed",
        AppEventKind::TurnEnded => "turn ended",
        AppEventKind::PlanWritten => "plan written",
        AppEventKind::TaskFinished => "task finished",
        AppEventKind::WorkflowRunEnded => "workflow run ended",
    }
}

/// `workflow` opened to edit, with what is wrong with its graph.
pub(super) fn detail(workflow: Workflow, definitions: Vec<String>) -> WorkflowDetail {
    WorkflowDetail {
        problems: problems(&workflow.graph),
        workflow,
        definitions,
    }
}

/// What is wrong with `graph`, placed for the UI.
pub(super) fn problems(graph: &Graph) -> Vec<GraphProblem> {
    graph
        .validate()
        .err()
        .unwrap_or_default()
        .into_iter()
        .map(GraphProblem::from)
        .collect()
}
