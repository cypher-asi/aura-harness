//! The workflow canvas's right-click menus through the window: a right
//! press on the empty canvas offers to add an agent, one on a node what
//! can be done to it.

use super::*;
use aura_ui_terminal::canvas::{AgentStep, Edge, Graph, Node, NodeKind, Trigger};
use aura_ui_terminal::{AgentsTab, WorkflowGraph};

/// A stage with a workflow open on the front tab: its ignition at (2, 2)
/// and a reviewer at (40, 2), joined when `joined`.
pub(super) fn workflow_stage_with(joined: bool) -> Stage {
    let mut stage = stage();
    stage.seed(false);
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(Node {
        id: "review".to_string(),
        kind: NodeKind::Agent(AgentStep {
            definition: "reviewer".to_string(),
            ..AgentStep::default()
        }),
        at: (40, 2),
    });
    if joined {
        graph.edges.push(Edge {
            from: "ignition".to_string(),
            to: "review".to_string(),
        });
    }
    let tui = &mut stage.shell.tabs.front_mut().tui;
    tui.select_pane_tab(PaneTab::Agents(AgentsTab::Workflows));
    tui.open_workflow_graph(WorkflowGraph {
        id: "wf".to_string(),
        name: "nightly".to_string(),
        graph,
        runs: Vec::new(),
    });
    stage.draw();
    stage
}

fn workflow_stage() -> Stage {
    workflow_stage_with(true)
}

/// The window point over the middle of canvas cell `(x, y)` of the open
/// workflow, unpanned.
pub(super) fn cell_point(stage: &Stage, (x, y): (u16, u16)) -> Point {
    let area = stage
        .shell
        .tabs
        .front()
        .tui
        .hosted_workflow()
        .expect("the window draws the canvas")
        .area;
    let cell = stage.shell.metrics.cell;
    let origin = stage
        .shell
        .metrics
        .origin(stage.shell.grid_area(), stage.shell.cols);
    let bar = tab_bar::height(&stage.shell.metrics);
    Point::new(
        origin.x + (f32::from(area.x + x) + 0.5) * cell.width,
        origin.y + (f32::from(area.y + y) + 0.5) * cell.height + bar,
    )
}

/// Right-click canvas cell `at` of the open workflow.
fn right_click_cell(stage: &mut Stage, at: (u16, u16)) {
    let point = cell_point(stage, at);
    stage.shell.pointer_moved(point);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
}

#[test]
fn right_clicking_the_empty_canvas_offers_to_add_an_agent() {
    let mut stage = workflow_stage();
    assert!(!stage.shell.text().contains("Add agent"));
    right_click_cell(&mut stage, (20, 15));
    let text = stage.shell.text();
    assert!(text.contains("Add agent"), "{text}");
}

#[test]
fn right_clicking_a_node_offers_what_can_be_done_to_it() {
    let mut stage = workflow_stage();
    assert!(!stage.shell.text().contains("Duplicate"));
    right_click_cell(&mut stage, (45, 3));
    let text = stage.shell.text();
    for item in ["Edit", "Duplicate", "Disconnect", "Delete"] {
        assert!(text.contains(item), "{item}: {text}");
    }
}

#[test]
fn the_run_bar_sits_over_the_canvas_with_its_button() {
    let stage = workflow_stage();
    let tui = &stage.shell.tabs.front().tui;
    let top = tui.hosted_workflow().expect("drawn").area.y;
    let text = stage.shell.text();
    let row = text.lines().nth(usize::from(top)).unwrap_or_default();
    let play = aura_ui::icon::Icon::Play.codepoint();
    assert!(row.contains(&format!("{play}  Run")), "{row}");
}

#[test]
fn dragging_from_an_out_pin_to_an_in_pin_wires_them() {
    let mut stage = workflow_stage_with(false);
    // The ignition's out-pin, then the reviewer's in-pin.
    let (from, to) = (cell_point(&stage, (25, 4)), cell_point(&stage, (40, 4)));
    stage.shell.pointer_moved(from);
    stage.shell.button(MouseButton::Left, true, stage.now);
    stage.shell.pointer_moved(to);
    stage.shell.button(MouseButton::Left, false, stage.now);
    stage.draw();
    let tui = &stage.shell.tabs.front().tui;
    let edges = &tui.hosted_workflow().expect("drawn").editor.graph().edges;
    assert_eq!(edges.len(), 1, "{edges:?}");
    assert_eq!(edges[0].to, "review");
}
