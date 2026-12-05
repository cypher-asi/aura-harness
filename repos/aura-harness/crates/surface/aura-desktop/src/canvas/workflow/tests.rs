// Pixel positions are compared as whole pixels.
#![allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]

use super::*;
use crate::grid::Palette;
use crate::scene::{Fill, Quad};
use aura_ui_terminal::canvas::{AgentStep, Graph, NodeKind, Trigger};
use aura_ui_terminal::{AgentsTab, App, PaneTab, Theme, WorkflowGraph};
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn theme() -> Theme {
    Theme::by_name("cyber")
}

fn colors() -> Colors {
    Colors::new(&theme(), Palette::from_theme(&theme()))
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

/// A mouse event at canvas cell `(x, y)` of the open workflow, unpanned.
fn at_cell(app: &App, kind: MouseEventKind, (x, y): (u16, u16)) -> MouseEvent {
    let area = app.hosted_workflow().unwrap().area;
    MouseEvent {
        kind,
        column: area.x + x,
        row: area.y + y,
        modifiers: KeyModifiers::NONE,
    }
}

/// A mouse event of `kind` at canvas cell `at` of the open workflow.
fn mouse(app: &mut App, kind: MouseEventKind, at: (u16, u16)) {
    let event = at_cell(app, kind, at);
    app.handle_mouse(event);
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
        colors: colors(),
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

fn solid(quads: &[Quad]) -> Vec<Quad> {
    quads
        .iter()
        .filter(|q| q.fill == Fill::Solid)
        .copied()
        .collect()
}

#[test]
fn the_terminal_leaves_a_hosted_canvas_blank_but_for_the_run_bar() {
    let app = app();
    let hosted = app.hosted_workflow().expect("hosted");
    assert!(!hosted.clip.is_empty(), "the window draws in its cells");
    let clipped: u32 = hosted
        .clip
        .iter()
        .map(|r| u32::from(r.width) * u32::from(r.height))
        .sum();
    let area = u32::from(hosted.area.width) * u32::from(hosted.area.height);
    assert!(clipped < area, "the run bar is over it");
    assert!(
        clipped > area - u32::from(hosted.area.width),
        "only part of the top row is the bar's"
    );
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
    for zoom in [1.0_f32, 2.0] {
        let (out, metrics, area) = quads(&app, zoom);
        let cell = metrics.cell;
        // The ignition's card, at cell (2, 2): its fill spans its 24 cells
        // across, zoomed.
        let left = (f32::from(area.x) * cell.width + 2.0 * cell.width * zoom).round();
        let width = (24.0 * cell.width * zoom).round();
        let fills = color_of(&out.under, colors().card_fill);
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
fn every_border_is_one_line_wide_at_every_zoom() {
    let app = app();
    for zoom in [1.0_f32, 2.0] {
        let (out, ..) = quads(&app, zoom);
        let borders = solid(&color_of(&out.under, colors().card_border));
        // Four sides a card, the ignition's too: no doubled ring. Zoomed
        // in, the second card runs off the canvas's right edge.
        let cards = if zoom > 1.0 { 7..=8 } else { 8..=8 };
        assert!(cards.contains(&borders.len()), "zoom {zoom}: {borders:?}");
        assert!(
            borders.iter().all(|q| q.w == 1 || q.h == 1),
            "zoom {zoom}: {borders:?}"
        );
    }
}

#[test]
fn the_selected_nodes_border_is_the_accent() {
    let mut app = app();
    let accent = colors().primary;
    let (rest, ..) = quads(&app, 1.0);
    assert!(solid(&color_of(&rest.under, accent)).is_empty());
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (45, 3));
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (45, 3));
    let (lit, ..) = quads(&app, 1.0);
    let sides = solid(&color_of(&lit.under, accent));
    assert_eq!(sides.len(), 4, "{sides:?}");
    assert!(sides.iter().all(|q| q.w == 1 || q.h == 1), "{sides:?}");
    // The other card keeps its border.
    assert_eq!(solid(&color_of(&lit.under, colors().card_border)).len(), 4);
}

#[test]
fn the_marks_and_pins_are_kit_icons_not_glyphs() {
    let app = app();
    let (out, metrics, area) = quads(&app, 1.0);
    let cell = metrics.cell;
    let masks: Vec<Quad> = out
        .over
        .iter()
        .filter(|q| q.fill == Fill::Mask)
        .copied()
        .collect();
    let near = |x: f32, y: f32| {
        masks.iter().any(|q| {
            let (cx, cy) = (q.x as f32 + q.w as f32 / 2.0, q.y as f32 + q.h as f32 / 2.0);
            (cx - x).abs() <= cell.width && (cy - y).abs() <= cell.height / 2.0
        })
    };
    let middle = (f32::from(area.y) + 2.0 + 2.5) * cell.height;
    let column = |c: f32| (f32::from(area.x) + c) * cell.width;
    assert!(near(column(2.0 + 24.0), middle), "the ignition's out-pin");
    assert!(near(column(40.0), middle), "the agent's in-pin");
    assert!(near(column(40.0 + 24.0), middle), "the agent's out-pin");
    assert!(!near(column(2.0), middle), "no in-pin on the ignition");
}

#[test]
fn a_wire_being_drawn_is_the_accent_and_snaps_to_an_in_pin() {
    let mut app = app();
    // A second agent to wire into, then a wire from the ignition's out-pin.
    app.edit_workflow(aura_ui_terminal::canvas::Edit::AddNode(
        aura_ui_terminal::canvas::Node {
            id: "late".to_string(),
            kind: NodeKind::Agent(AgentStep::default()),
            at: (40, 12),
        },
    ));
    draw(&mut app);
    let accent = colors().primary;
    let (rest, ..) = quads(&app, 1.0);
    let before = solid(&color_of(&rest.under, accent)).len();
    let accent_icons = |l: &Layers| {
        color_of(&l.over, accent)
            .iter()
            .filter(|q| q.fill == Fill::Mask)
            .count()
    };
    let marks = accent_icons(&rest);
    mouse(&mut app, MouseEventKind::Down(MouseButton::Left), (25, 4));
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), (33, 16));
    let (loose, ..) = quads(&app, 1.0);
    let wire = solid(&color_of(&loose.under, accent));
    assert!(wire.len() > before, "the loose wire: {wire:?}");
    mouse(&mut app, MouseEventKind::Drag(MouseButton::Left), (40, 14));
    let editor = &app.hosted_workflow().unwrap().editor;
    assert!(matches!(
        editor.gesture(),
        Some(aura_ui_terminal::canvas::Gesture::Connect {
            target: Some(2),
            ..
        })
    ));
    let (snapped, ..) = quads(&app, 1.0);
    assert_eq!(
        accent_icons(&snapped),
        marks + 3,
        "the wire's head and both pins it joins light"
    );
    mouse(&mut app, MouseEventKind::Up(MouseButton::Left), (40, 14));
    let graph = app.hosted_workflow().unwrap().editor.graph().clone();
    assert!(graph.edges.iter().any(|e| e.to == "late"));
}

#[test]
fn zoomed_far_out_text_is_bars_and_only_icons_stay_shapes() {
    let app = app();
    let (near, ..) = quads(&app, 1.0);
    let (far, ..) = quads(&app, 0.25);
    let shapes = |l: &Layers| l.over.iter().filter(|q| q.fill != Fill::Solid).count();
    assert!(shapes(&far) < shapes(&near), "glyphs went to bars");
    assert!(
        far.over.iter().any(|q| q.fill == Fill::Solid),
        "the bars text is drawn as"
    );
}

#[test]
fn a_dragged_node_follows_the_pointer_between_cells() {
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
    let colors = colors();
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
        color_of(&out.under, colors.card_fill)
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
