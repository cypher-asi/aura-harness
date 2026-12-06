//! Drawing and moving a workflow's edges with the pointer through the
//! app, as the desktop window sends it (`App::handle_mouse` in screen
//! cells over the hosted canvas), each press and release a near miss of
//! the pin it means.

// Test helpers fail the test when the setup they build is missing.
#![allow(clippy::expect_used)]

use aura_ui_terminal::canvas::{AgentStep, Edge, Edit, Graph, Hit, Node, NodeKind, Trigger};
use aura_ui_terminal::{AgentsTab, App, PaneTab, Theme, WorkflowGraph};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn edge(from: &str, to: &str) -> Edge {
    Edge {
        from: from.to_string(),
        to: to.to_string(),
    }
}

fn agent(id: &str, at: (u16, u16)) -> Node {
    Node {
        id: id.to_string(),
        kind: NodeKind::Agent(AgentStep {
            definition: "reviewer".to_string(),
            ..AgentStep::default()
        }),
        at,
    }
}

/// The app with a workflow open on the window's canvas, unpanned at zoom
/// 1: the ignition at (2, 2), `review` at (40, 2) and `late` at (40, 14),
/// the ignition joined to `review` when `joined`. Its out-pin is at
/// (26, 4.5); `review`'s in-pin at (40, 4.5), `late`'s at (40, 16.5).
fn app(joined: bool) -> App {
    let mut graph = Graph::new(Trigger::Manual);
    graph.nodes.push(agent("review", (40, 2)));
    graph.nodes.push(agent("late", (40, 14)));
    if joined {
        graph.edges.push(edge("ignition", "review"));
    }
    let mut app = App::new();
    app.set_host_canvas(true);
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Workflows));
    app.open_workflow_graph(WorkflowGraph {
        id: "wf".to_string(),
        name: "nightly".to_string(),
        graph,
        runs: Vec::new(),
    });
    let mut terminal = Terminal::new(TestBackend::new(200, 40)).expect("a test terminal");
    let theme = Theme::by_name("cyber");
    terminal
        .draw(|frame| aura_ui_terminal::render(frame, &mut app, &theme))
        .expect("drawn");
    app
}

/// A mouse event of `kind` at canvas cell `(x, y)`.
fn mouse(app: &mut App, kind: MouseEventKind, (x, y): (u16, u16)) {
    let area = app.hosted_workflow().expect("on the window's canvas").area;
    app.handle_mouse(MouseEvent {
        kind,
        column: area.x + x,
        row: area.y + y,
        modifiers: KeyModifiers::NONE,
    });
}

/// Press at `from`, drag through the middle of the canvas to `to` and
/// let go there.
fn drag(app: &mut App, from: (u16, u16), to: (u16, u16)) {
    mouse(app, MouseEventKind::Down(MouseButton::Left), from);
    mouse(app, MouseEventKind::Drag(MouseButton::Left), (33, 10));
    mouse(app, MouseEventKind::Drag(MouseButton::Left), to);
    mouse(app, MouseEventKind::Up(MouseButton::Left), to);
}

fn graph(app: &App) -> Graph {
    let hosted = app.hosted_workflow().expect("on the window's canvas");
    hosted.editor.graph().clone()
}

#[test]
fn an_edge_is_drawn_from_near_an_out_pin_to_near_an_in_pin() {
    let mut app = app(false);
    // Two columns and a row off the ignition's out-pin: it lights.
    mouse(&mut app, MouseEventKind::Moved, (27, 5));
    let hover = app.hosted_workflow().and_then(|h| h.editor.hover());
    assert_eq!(hover, Some(Hit::Port(0)));
    // Let go three columns and a row short of `review`'s in-pin.
    drag(&mut app, (27, 5), (37, 5));
    assert_eq!(graph(&app).edges, [edge("ignition", "review")]);
}

#[test]
fn an_edge_picked_up_by_its_end_moves_to_another_node() {
    let mut app = app(true);
    // Near `review`'s in-pin the edge into it lights, ready to pick up.
    mouse(&mut app, MouseEventKind::Moved, (38, 3));
    let hovered = app.hosted_workflow().and_then(|h| h.editor.hovered_edge());
    assert_eq!(hovered, Some(0));
    // Picked up there and let go near `late`'s in-pin.
    drag(&mut app, (38, 3), (37, 17));
    assert_eq!(graph(&app).edges, [edge("ignition", "late")]);
    let mut editor = app.hosted_workflow().expect("open").editor.clone();
    assert_eq!(
        editor.take_edits(),
        [
            Edit::Disconnect(edge("ignition", "review")),
            Edit::Connect(edge("ignition", "late")),
        ]
    );
}

#[test]
fn an_edge_picked_up_and_let_go_on_nothing_stays_where_it_was() {
    let mut app = app(true);
    drag(&mut app, (38, 3), (90, 30));
    assert_eq!(graph(&app).edges, [edge("ignition", "review")]);
    let mut editor = app.hosted_workflow().expect("open").editor.clone();
    assert!(editor.take_edits().is_empty());
}
