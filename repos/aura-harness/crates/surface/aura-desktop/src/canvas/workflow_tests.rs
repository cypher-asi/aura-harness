// Pixel positions are compared as whole pixels.
#![allow(clippy::cast_possible_truncation)]

use super::*;
use crate::grid::Palette;
use crate::scene::Quad;
use aura_ui_terminal::canvas::{AgentStep, Graph, NodeKind, Trigger};
use aura_ui_terminal::{AgentsTab, App, PaneTab, Theme, WorkflowGraph};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn theme() -> Theme {
    Theme::by_name("cyber")
}

/// A hosted app with a workflow open: its ignition at (2, 2) and an agent
/// at (40, 2), joined. Drawn once, so the canvas knows its cells.
fn app() -> App {
    let mut graph = Graph::new(Trigger::Schedule {
        cron: "0 9 * * *".to_string(),
    });
    graph.nodes.push(aura_ui_terminal::canvas::Node {
        id: "review".to_string(),
        kind: NodeKind::Agent(AgentStep {
            definition: "reviewer".to_string(),
            ..AgentStep::default()
        }),
        at: (40, 2),
    });
    graph.edges.push(aura_ui_terminal::canvas::Edge {
        from: graph.nodes[0].id.clone(),
        to: "review".to_string(),
    });
    let mut app = App::new();
    app.set_host_canvas(true);
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Workflows));
    app.open_workflow_graph(WorkflowGraph {
        id: "wf".to_string(),
        name: "nightly".to_string(),
        graph,
        runs: Vec::new(),
    });
    draw(&mut app);
    app
}

fn draw(app: &mut App) {
    let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
    let theme = theme();
    terminal
        .draw(|frame| aura_ui_terminal::render(frame, app, &theme))
        .unwrap();
}

/// The canvas's quads, the grid's top left at the window's.
fn quads(app: &App, zoom: f32) -> (Layers, Metrics, ratatui::layout::Rect) {
    let mut hosted = app
        .hosted_workflow()
        .expect("hosted, so the window draws it");
    let mut editor = hosted.editor.clone();
    editor.view.zoom = zoom;
    editor.view.pan = (0.0, 0.0);
    hosted.editor = &editor;
    let canvas = WorkflowCanvas {
        hosted,
        colors: Colors::new(&theme(), Palette::from_theme(&theme())),
        pointer: None,
    };
    let metrics = Metrics::new(14.0);
    let mut out = Layers::default();
    crate::text::with(|text| canvas.quads(text, metrics, Point::new(0.0, 0.0), &mut out));
    (out, metrics, hosted.area)
}

fn color_of(quads: &[Quad], color: Color) -> Vec<Quad> {
    quads
        .iter()
        .filter(|q| q.color == rgba(color))
        .copied()
        .collect()
}

#[test]
fn the_terminal_leaves_a_hosted_canvas_blank_for_the_window() {
    let app = app();
    let hosted = app.hosted_workflow().expect("hosted");
    assert!(!hosted.clip.is_empty(), "the window draws in its cells");
    let clipped: u32 = hosted
        .clip
        .iter()
        .map(|r| u32::from(r.width) * u32::from(r.height))
        .sum();
    let area = u32::from(hosted.area.width) * u32::from(hosted.area.height);
    assert_eq!(clipped, area, "nothing covers it");
}

#[test]
fn another_app_in_front_has_no_canvas_until_workflows_comes_back() {
    let mut app = app();
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    draw(&mut app);
    assert!(
        app.hosted_workflow().is_none(),
        "the window draws no canvas over CHANNELS"
    );
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Workflows));
    draw(&mut app);
    let hosted = app.hosted_workflow().expect("back as it was left");
    assert!(!hosted.clip.is_empty());
}

#[test]
fn a_node_is_drawn_at_its_cells_times_the_zoom() {
    let app = app();
    let colors = Colors::new(&theme(), Palette::from_theme(&theme()));
    for zoom in [1.0_f32, 2.0] {
        let (out, metrics, area) = quads(&app, zoom);
        let cell = metrics.cell;
        // The ignition's card, at cell (2, 2): its fill spans its 24 cells
        // across, zoomed.
        let left = (f32::from(area.x) * cell.width + 2.0 * cell.width * zoom).round();
        let width = (24.0 * cell.width * zoom).round();
        let fills = color_of(&out.under, colors.bg);
        assert!(
            fills
                .iter()
                .any(|q| (q.x - left as i32).abs() <= 3
                    && (i64::from(q.w) - width as i64).abs() <= 6),
            "zoom {zoom}: no card at {left}, {width} wide in {fills:?}"
        );
    }
}

#[test]
fn the_ignition_has_its_own_doubled_border_and_the_edge_its_arrow() {
    let app = app();
    let colors = Colors::new(&theme(), Palette::from_theme(&theme()));
    let (out, ..) = quads(&app, 1.0);
    // Two rings of four sides each in the ignition's color.
    assert_eq!(color_of(&out.under, colors.success).len(), 8);
    // The edge's stretches and its arrowhead, in the muted color.
    assert!(color_of(&out.under, colors.muted).len() > 4);
}

#[test]
fn zoomed_far_out_text_is_bars_and_glyphs_are_none() {
    let app = app();
    let (near, ..) = quads(&app, 1.0);
    let (far, ..) = quads(&app, 0.25);
    assert!(
        near.over
            .iter()
            .any(|q| q.fill != crate::scene::Fill::Solid),
        "glyphs"
    );
    assert!(
        far.over.iter().all(|q| q.fill == crate::scene::Fill::Solid),
        "bars"
    );
}

#[test]
fn a_dragged_node_follows_the_pointer_between_cells() {
    use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
    let mut app = app();
    let area = app.hosted_workflow().unwrap().area;
    let press = |kind, column| MouseEvent {
        kind,
        column,
        row: area.y + 3,
        modifiers: KeyModifiers::NONE,
    };
    // Grab the agent at cell (43, 3), three cells in from its corner.
    app.handle_mouse(press(MouseEventKind::Down(MouseButton::Left), area.x + 43));
    app.handle_mouse(press(MouseEventKind::Drag(MouseButton::Left), area.x + 45));
    draw(&mut app);
    let hosted = app.hosted_workflow().unwrap();
    let metrics = Metrics::new(14.0);
    let colors = Colors::new(&theme(), Palette::from_theme(&theme()));
    let card_left = |pointer_x: f32| {
        let canvas = WorkflowCanvas {
            hosted,
            colors,
            pointer: Some(Point::new(
                pointer_x,
                (f32::from(area.y) + 3.5) * metrics.cell.height,
            )),
        };
        let mut out = Layers::default();
        crate::text::with(|text| canvas.quads(text, metrics, Point::new(0.0, 0.0), &mut out));
        color_of(&out.under, colors.bg)
            .iter()
            .map(|q| q.x)
            .filter(|&x| x > (f32::from(area.x + 20) * metrics.cell.width) as i32)
            .min()
    };
    let cell = metrics.cell.width;
    let here = card_left((f32::from(area.x) + 45.5) * cell).expect("drawn");
    let a_third_on = card_left((f32::from(area.x) + 45.5 + 0.33) * cell).expect("drawn");
    let moved = a_third_on - here;
    assert!(
        moved > 0 && (moved as f32) < cell,
        "a fraction of a cell: {moved}px"
    );
}
