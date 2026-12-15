//! An open workflow's right-hand panel in the window: its bar is the
//! window's own, with HISTORY and NODE; HISTORY's runs paint from their
//! view, each with its outcome's icon from the kit; and a click on a run,
//! at the list's taller pitch, opens its detail.

use super::panels::{list_of, on_row, view_of};
use crate::shell::tests::{stage, Stage};
use aura_ui::icon::Icon;
use aura_ui_terminal::canvas::{AgentStep, Graph, Node, NodeKind, Run, RunStatus, Trigger};
use aura_ui_terminal::view::ListRow;
use aura_ui_terminal::{AgentsTab, Pane, PaneTab, WorkflowGraph, WorkflowPanel, WorkflowTab};
use winit::event::MouseButton;

const HISTORY: PaneTab = PaneTab::Workflow(WorkflowTab::History);

fn run(id: &str, ignition: &str, status: RunStatus) -> Run {
    Run {
        id: id.into(),
        ignition: ignition.into(),
        status,
        started_ms: 1_704_200_000_000,
        ended_ms: Some(1_704_200_125_000),
        steps: Vec::new(),
    }
}

/// The window with WORKFLOWS in front and a workflow of two runs open.
fn opened() -> Stage {
    let mut h = stage();
    super::fixtures::seed(&mut h);
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(Node {
        id: "review".into(),
        kind: NodeKind::Agent(AgentStep {
            definition: "reviewer".into(),
            ..AgentStep::default()
        }),
        at: (40, 2),
    });
    let tui = &mut h.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Workflows));
    tui.open_workflow_graph(WorkflowGraph {
        id: "wf".into(),
        name: "nightly".into(),
        graph,
        runs: vec![
            run("r2", "schedule", RunStatus::Ok),
            run("r1", "webhook", RunStatus::Failed),
        ],
    });
    tui.settle_tab_swipes();
    h.shell.frame(h.now);
    h
}

#[test]
fn the_panels_bar_is_the_windows_with_history_then_node() {
    let mut h = opened();
    h.shell.frame(h.now);
    let (labels, icons) = h.shell.chrome.bar_tabs(Pane::Side);
    assert_eq!(labels, ["HISTORY", "NODE"]);
    assert!(icons.is_empty(), "{icons:?}");
    let tui = &h.shell.tabs.front().tui;
    assert_eq!(tui.workflow_tab(), Some(WorkflowTab::History));
}

#[test]
fn each_run_paints_from_its_view_with_its_outcome_icon_from_the_kit() {
    let h = opened();
    let list = list_of(&h, HISTORY);
    let glyphs: Vec<String> = (list.rows.iter())
        .filter_map(ListRow::item)
        .map(|item| item.icon.glyph().to_owned())
        .collect();
    let wanted = [Icon::Succeeded, Icon::Failed].map(|icon| icon.codepoint().to_string());
    assert_eq!(glyphs, wanted);
}

#[test]
fn a_click_on_a_run_at_the_taller_pitch_opens_its_detail() {
    let mut h = opened();
    // Two grid rows a run: the second run's first is row 2.
    h.shell.pointer_moved(on_row(&h, HISTORY, 2));
    h.shell.button(MouseButton::Left, true, h.now);
    h.shell.button(MouseButton::Left, false, h.now);
    h.shell.frame(h.now);
    let tui = &h.shell.tabs.front().tui;
    let panel = tui.open_workflow_state().map(|workflow| workflow.panel);
    assert_eq!(panel, Some(WorkflowPanel::Log { run: 1 }));
    assert!(
        view_of(&h, HISTORY).list().is_none(),
        "the detail is a document"
    );
}
