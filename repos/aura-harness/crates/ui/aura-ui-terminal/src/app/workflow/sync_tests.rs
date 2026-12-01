//! An open workflow in step with the core: opened from its detail, edits
//! saved against its version, a stale save replayed onto the newer one,
//! and runs and steps shown as the core reports them.

use super::*;
use crate::app::apps::workflows::tests::views;
use crate::app::AgentsTab;
use crate::canvas::{Hit, RunStatus};
use crate::events::{SaveRejection, UiCommand, WorkflowDetail, WorkflowRequest, WorkflowUpdate};
use aura_core_workflows as core;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use tokio::sync::mpsc;

fn id<T: TryFrom<String>>(text: &str) -> T
where
    T::Error: std::fmt::Debug,
{
    T::try_from(text.to_string()).unwrap()
}

fn node(name: &str, x: f32, kind: core::NodeKind) -> core::Node {
    core::Node {
        id: id(name),
        label: format!("{name} label"),
        position: core::Position { x, y: 2.0 },
        kind,
    }
}

fn agent(definition: &str) -> core::NodeKind {
    core::NodeKind::Agent(core::AgentNode {
        definition: definition.to_string(),
        instructions: core::Template("Review the PR".to_string()),
        placement: core::Placement::Cloud,
        model: None,
        timeout_ms: core::DEFAULT_TIMEOUT_MS,
        retry: core::Retry {
            max_attempts: 3,
            backoff_ms: 500,
        },
    })
}

/// Workflow `wf-1` at `version`: a manual ignition and a reviewer, joined.
pub(super) fn workflow(version: u32) -> core::Workflow {
    core::Workflow {
        id: id("wf-1"),
        name: "nightly".to_string(),
        description: String::new(),
        version: core::WorkflowVersion(version),
        enabled: true,
        graph: core::Graph {
            nodes: vec![
                node(
                    "start",
                    2.0,
                    core::NodeKind::Ignition(core::Ignition::Manual),
                ),
                node("review", 40.0, agent("reviewer")),
            ],
            edges: vec![core::Edge {
                id: id("e-kept"),
                from: id("start"),
                to: id("review"),
            }],
        },
        project_id: None,
        created_at_ms: 0,
        updated_at_ms: 0,
    }
}

fn detail(version: u32) -> UiCommand {
    UiCommand::WorkflowUpdate(WorkflowUpdate::SetWorkflow(Box::new(WorkflowDetail {
        workflow: workflow(version),
        problems: Vec::new(),
        definitions: Vec::new(),
    })))
}

/// The requests sent since last asked.
pub(super) fn requests(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<WorkflowRequest> {
    std::iter::from_fn(|| rx.try_recv().ok())
        .filter_map(|event| match event {
            UiEvent::WorkflowRequest(request) => Some(request),
            _ => None,
        })
        .collect()
}

/// WORKFLOWS listing `wf-1` and opening it: the canvas comes from its
/// detail at version 4.
pub(super) fn opened() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, mut rx) = mpsc::channel(64);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Workflows);
    app.show_workflow_rows(views());
    app.open_workflow("wf-1");
    let asked = requests(&mut rx);
    assert!(
        matches!(&asked[..], [WorkflowRequest::List, WorkflowRequest::Open(open), WorkflowRequest::History { .. }] if open.as_str() == "wf-1"),
        "{asked:?}"
    );
    app.process_command(detail(4));
    let state = app.open_workflow_state().expect("the canvas is up");
    assert_eq!(state.editor.graph().nodes.len(), 2);
    (app, rx)
}

/// Drag node `review` (at 40, 2) by `dx` cells, screen at canvas cells.
fn drag_review(app: &mut App, dx: u16) {
    let area = app.open_workflow_state().unwrap().editor.view.area;
    let at = |x: u16| MouseEvent {
        kind: MouseEventKind::Moved,
        column: area.x + x,
        row: area.y + 3,
        modifiers: KeyModifiers::NONE,
    };
    let press = at(42);
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        ..press
    });
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Drag(MouseButton::Left),
        ..at(42 + dx)
    });
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Up(MouseButton::Left),
        ..at(42 + dx)
    });
}

fn draw(app: &mut App) {
    let backend = ratatui::backend::TestBackend::new(200, 40);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &crate::Theme::cyber()))
        .unwrap();
}

#[test]
fn the_core_graph_maps_onto_the_canvas_and_back_losing_nothing() {
    let workflow = workflow(4);
    let graph = crate::canvas::core::graph_of(&workflow.graph);
    assert_eq!(graph.nodes[0].at, (2, 2));
    assert!(graph.nodes[0].is_ignition());
    let back = crate::canvas::core::core_graph(&graph, &workflow.graph).unwrap();
    assert_eq!(back, workflow.graph, "a round trip changes nothing");
}

#[test]
fn an_edit_saves_the_whole_graph_against_the_version_it_was_made_on() {
    let (mut app, mut rx) = opened();
    draw(&mut app);
    drag_review(&mut app, 6);
    let saves: Vec<_> = requests(&mut rx)
        .into_iter()
        .filter_map(|r| match r {
            WorkflowRequest::SaveGraph {
                base_version,
                graph,
                ..
            } => Some((base_version, graph)),
            _ => None,
        })
        .collect();
    let [(version, graph)] = &saves[..] else {
        panic!("one save: {saves:?}");
    };
    assert_eq!(*version, core::WorkflowVersion(4));
    let review = graph
        .nodes
        .iter()
        .find(|n| n.id.as_str() == "review")
        .unwrap();
    assert!(
        (review.position.x - 46.0).abs() < f32::EPSILON,
        "{review:?}"
    );
    assert_eq!(
        review.label, "review label",
        "what the canvas doesn't hold is kept"
    );
    assert!(matches!(&review.kind, core::NodeKind::Agent(a) if a.retry.max_attempts == 3));
    assert_eq!(graph.edges[0].id.as_str(), "e-kept");

    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::Saved {
        id: id("wf-1"),
        version: core::WorkflowVersion(5),
    }));
    let state = app.open_workflow_state().unwrap();
    assert!(state.unsaved.is_empty());
    assert_eq!(
        state.base.as_ref().unwrap().version,
        core::WorkflowVersion(5)
    );
}

#[test]
fn a_stale_save_reloads_and_replays_the_unsaved_edits_then_saves_again() {
    let (mut app, mut rx) = opened();
    draw(&mut app);
    drag_review(&mut app, 6);
    requests(&mut rx);
    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::SaveRejected {
        id: id("wf-1"),
        reason: SaveRejection::Stale,
        current: core::WorkflowVersion(7),
    }));
    let notice = app.open_workflow_state().unwrap().notice.clone().unwrap();
    assert!(notice.contains("Changed elsewhere"), "{notice}");

    // The stored one, changed elsewhere, follows.
    app.process_command(detail(7));
    let state = app.open_workflow_state().unwrap();
    let review = state.editor.graph().node("review").unwrap();
    assert_eq!(review.at, (46, 2), "the move is replayed");
    assert!(state.notice.as_ref().unwrap().contains("kept"));
    let again: Vec<_> = requests(&mut rx)
        .into_iter()
        .filter_map(|r| match r {
            WorkflowRequest::SaveGraph { base_version, .. } => Some(base_version),
            _ => None,
        })
        .collect();
    assert_eq!(
        again,
        [core::WorkflowVersion(7)],
        "saved again on the newer one"
    );
}

/// A running step of node `review`, run by `REV1`.
fn review_running() -> core::RunStep {
    core::RunStep {
        node: id("review"),
        label: "review".to_string(),
        attempt: 1,
        agent: Some(core::AgentRef {
            id: "ab".repeat(32),
            code: Some("REV1".to_string()),
        }),
        started_at_ms: Some(1_000),
        ended_at_ms: None,
        status: core::StepStatus::Running,
        input_summary: String::new(),
        output_summary: String::new(),
        error: None,
        tool_calls: 0,
        cost_usd: None,
        record_seqs: None,
    }
}

#[test]
fn runs_and_their_steps_show_on_the_canvas_as_they_come() {
    let (mut app, mut rx) = opened();
    let summary = core::RunSummary {
        run_id: id("r-1"),
        workflow_id: id("wf-1"),
        version: core::WorkflowVersion(4),
        fired_by: core::IgnitionFireKind::Manual,
        status: core::RunStatus::Running,
        started_at_ms: 1_000,
        ended_at_ms: None,
        cost_usd: None,
    };
    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::RunChanged(
        summary.clone(),
    )));
    assert_eq!(app.open_workflow_state().unwrap().runs.len(), 1);

    // A click on it opens its log, which asks for its steps.
    requests(&mut rx);
    draw(&mut app);
    let rows = app.open_workflow_state().unwrap().panel_rows;
    let rows = rows.expect("the runs are drawn");
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: rows.x + 2,
        row: rows.y,
        modifiers: KeyModifiers::NONE,
    });
    let asked = requests(&mut rx);
    assert!(
        matches!(&asked[..], [WorkflowRequest::RunLog(run)] if run.as_str() == "r-1"),
        "{asked:?}"
    );

    let step = review_running();
    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::StepChanged {
        run_id: id("r-1"),
        step,
    }));
    let state = app.open_workflow_state().unwrap();
    let run = state.shown_run().unwrap();
    assert_eq!(
        run.status_of("review"),
        Some(RunStatus::Running),
        "the node shows it running"
    );
    assert_eq!(run.steps[0].agent_code, "REV1");
    let at = state.editor.graph().node("review").unwrap().at;
    assert_eq!(state.editor.index().hit(at), Some(Hit::Node(1)));
}

#[test]
fn a_refusal_shows_on_the_canvas_and_closing_closes_the_list_too() {
    let (mut app, _rx) = opened();
    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::ActionFailed {
        id: Some(id("wf-1")),
        message: "Workflows can't be run yet".to_string(),
    }));
    draw(&mut app);
    let notice = app.open_workflow_state().unwrap().notice.clone();
    assert_eq!(notice.as_deref(), Some("Workflows can't be run yet"));
    app.close_workflow_graph();
    assert_eq!(app.open_workflow_id(), None);
}
