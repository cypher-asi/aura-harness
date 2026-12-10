use super::*;
use crate::canvas::{AgentStep, Edge, NodeKind, Placement, RunStatus, RunStep, Trigger};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// 2024-01-02 12:53:20 on the reader's clock, a fixed time.
fn day() -> u64 {
    crate::wall_clock::local_ms(2024, 1, 2, (12, 53, 20))
}

fn step(node: &str, code: &str, at: u64) -> RunStep {
    RunStep {
        node: node.to_string(),
        agent_code: code.to_string(),
        agent_id: format!("{node}-agent"),
        status: RunStatus::Ok,
        started_ms: day() + at,
        ended_ms: Some(day() + at + 65_000),
        inputs: "the PR list".to_string(),
        outputs: "2 reviews".to_string(),
    }
}

/// A workflow: a schedule ignition, then `review` (rust-engineer, in the
/// cloud), then `write` (researcher, local); two runs, the newest first.
pub(crate) fn workflow() -> WorkflowGraph {
    let mut graph = Graph::new(Trigger::Schedule {
        cron: "0 9 * * *".to_string(),
    });
    let agent = |id: &str, definition: &str, x, placement| crate::canvas::Node {
        id: id.to_string(),
        kind: NodeKind::Agent(AgentStep {
            definition: definition.to_string(),
            placement,
            prompt: format!("{id} the open PRs"),
            ..AgentStep::default()
        }),
        at: (x, 2),
    };
    graph
        .nodes
        .push(agent("review", "rust-engineer", 34, Placement::Cloud));
    graph
        .nodes
        .push(agent("write", "researcher", 66, Placement::Local));
    for (from, to) in [("ignition", "review"), ("review", "write")] {
        graph.edges.push(Edge {
            from: from.to_string(),
            to: to.to_string(),
        });
    }
    let run = |id: &str, ignition: &str, status| Run {
        id: id.to_string(),
        ignition: ignition.to_string(),
        status,
        started_ms: day(),
        ended_ms: Some(day() + 125_000),
        steps: vec![
            step("ignition", "IGN", 0),
            step("review", "RUS12", 1_000),
            step("write", "RES3", 70_000),
        ],
    };
    WorkflowGraph {
        id: "wf1".to_string(),
        name: "PR review".to_string(),
        graph,
        runs: vec![
            run("r2", "schedule 09:00", RunStatus::Ok),
            run("r1", "webhook /deploy", RunStatus::Failed),
        ],
    }
}

pub(crate) fn mouse(kind: MouseEventKind, column: u16, row: u16) -> MouseEvent {
    MouseEvent {
        kind,
        column,
        row,
        modifiers: KeyModifiers::NONE,
    }
}

/// The app with WORKFLOWS in front and the workflow open, drawn 160 by 40.
pub(crate) fn opened() -> (App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (tx, rx) = tokio::sync::mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.select_pane_tab(crate::PaneTab::Agents(AgentsTab::Workflows));
    app.open_workflow_graph(workflow());
    draw(&mut app);
    (app, rx)
}

pub(crate) fn draw(app: &mut App) -> ratatui::buffer::Buffer {
    let backend = ratatui::backend::TestBackend::new(160, 40);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &crate::Theme::cyber()))
        .unwrap();
    terminal.backend().buffer().clone()
}

pub(crate) fn text(buffer: &ratatui::buffer::Buffer) -> String {
    let area = buffer.area;
    (area.top()..area.bottom())
        .map(|y| {
            (area.left()..area.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The screen cell over canvas cell `at` of the open workflow.
fn on_screen(app: &App, at: (u16, u16)) -> (u16, u16) {
    let view = app.open_workflow_state().unwrap().editor.view;
    let (x, y) = view.screen_of((f32::from(at.0), f32::from(at.1)));
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let x = view.area.x + x as u16;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let y = view.area.y + y as u16;
    (x, y)
}

#[test]
fn the_canvas_shows_the_ignition_and_each_agent_and_the_runs_beside_it() {
    let (mut app, _rx) = opened();
    let screen = text(&draw(&mut app));
    assert!(screen.contains("\u{26a1} schedule"), "{screen}");
    assert!(screen.contains("0 9 * * *"), "{screen}");
    assert!(screen.contains("@ rust-engineer"), "{screen}");
    assert!(
        screen.contains("\u{2601}") && screen.contains("cloud"),
        "{screen}"
    );
    assert!(screen.contains("local"), "{screen}");
    assert!(
        screen.contains('\u{2554}'),
        "the ignition's double border: {screen}"
    );
    assert!(screen.contains('\u{25b6}'), "an edge's arrowhead: {screen}");
    // HISTORY, newest first, with how long each run took.
    assert!(
        screen.contains("HISTORY") && screen.contains("NODE"),
        "{screen}"
    );
    let newest = screen.find("schedule 09:00").unwrap();
    let older = screen.find("webhook /deploy").unwrap();
    assert!(newest < older);
    assert!(screen.contains("2m 05s"), "{screen}");
}

#[test]
fn the_selected_run_is_lit_on_the_fill_and_the_others_read_in_the_first_tier() {
    let (mut app, _rx) = opened();
    let buffer = draw(&mut app);
    let screen = text(&buffer);
    let cell = |needle: &str| {
        let y = screen
            .lines()
            .position(|line| line.contains(needle))
            .unwrap();
        let line = screen.lines().nth(y).unwrap();
        let x = line[..line.find(needle).unwrap()].chars().count();
        buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())].clone()
    };
    let theme = crate::Theme::cyber();
    let selected = cell("schedule 09:00");
    assert_eq!(selected.bg, theme.colors.selection);
    assert_eq!(selected.fg, theme.colors.on_selection);
    let other = cell("webhook /deploy");
    assert_ne!(other.bg, theme.colors.selection);
    assert_eq!(other.fg, theme.colors.list_primary);
}

#[test]
fn selecting_a_node_shows_its_settings_and_nothing_brings_the_runs_back() {
    let (mut app, _rx) = opened();
    let (x, y) = on_screen(&app, (40, 3));
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), x, y));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), x, y));
    let screen = text(&draw(&mut app));
    assert!(screen.contains("NODE  rust-engineer"), "{screen}");
    assert!(screen.contains("Prompt     review the open"), "{screen}");
    assert!(screen.contains("Placement"), "{screen}");
    assert_eq!(app.workflow_tab(), Some(WorkflowTab::Node));
    let (x, y) = on_screen(&app, (60, 20));
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), x, y));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), x, y));
    assert_eq!(app.workflow_tab(), Some(WorkflowTab::History));
    assert!(text(&draw(&mut app)).contains("schedule 09:00"));
}

#[test]
fn a_run_opens_its_log_in_order_and_a_link_opens_the_agent() {
    let (mut app, mut rx) = opened();
    let buffer = draw(&mut app);
    let screen = text(&buffer);
    let y = screen
        .lines()
        .position(|line| line.contains("webhook /deploy"))
        .unwrap();
    let x = screen.lines().nth(y).unwrap().find("webhook").unwrap();
    let column = u16::try_from(screen.lines().nth(y).unwrap()[..x].chars().count()).unwrap();
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        column,
        u16::try_from(y).unwrap(),
    ));
    let screen = text(&draw(&mut app));
    assert!(screen.contains("Started by  webhook /deploy"), "{screen}");
    let at = |code: &str| {
        screen
            .find(code)
            .unwrap_or_else(|| panic!("{code}: {screen}"))
    };
    assert!(
        at("IGN") < at("RUS12") && at("RUS12") < at("RES3"),
        "in the order they ran"
    );
    assert!(screen.contains("the PR list"), "{screen}");

    // The first link is the button back to the runs, then each step's
    // agent.
    let links = &app.open_workflow_state().unwrap().links;
    assert_eq!(links[0].1, PanelLink::Back);
    let review = PanelLink::Agent("review-agent".to_string());
    let link = links.iter().find(|(_, l)| *l == review).unwrap().0;
    while rx.try_recv().is_ok() {}
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        link.x + 1,
        link.y,
    ));
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "review-agent"));
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    let panel = app.open_workflow_state().unwrap().panel;
    assert_eq!(panel, WorkflowPanel::History, "Esc goes back to the runs");
}

#[test]
fn nodes_are_dragged_connected_and_deleted_from_the_app() {
    let (mut app, _rx) = opened();
    let (x, y) = on_screen(&app, (70, 3));
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), x, y));
    app.handle_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), x, y + 10));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), x, y + 10));
    let moved = app
        .open_workflow_state()
        .unwrap()
        .editor
        .graph()
        .node("write")
        .unwrap()
        .at;
    assert_eq!(moved, (66, 12));
    app.handle_key(KeyEvent::from(KeyCode::Delete));
    let graph = app.open_workflow_state().unwrap().editor.graph();
    assert!(graph.node("write").is_none());
    assert_eq!(graph.edges.len(), 1, "its edge went with it");
    let edits = app.take_workflow_edits();
    assert_eq!(edits.len(), 2, "{edits:?}");
}

#[test]
fn the_wheel_over_the_canvas_pans_and_zooms_and_never_selects() {
    let (mut app, _rx) = opened();
    let (x, y) = on_screen(&app, (40, 3));
    app.handle_mouse(mouse(MouseEventKind::Moved, x, y));
    let before = app.open_workflow_state().unwrap().editor.hover();
    assert!(before.is_some());
    let mut zoom = mouse(MouseEventKind::ScrollDown, x, y);
    zoom.modifiers = KeyModifiers::CONTROL;
    app.handle_mouse(zoom);
    let editor = &app.open_workflow_state().unwrap().editor;
    assert!(
        (editor.view.zoom - 0.5).abs() < f32::EPSILON,
        "the terminal's next level out"
    );
    assert_eq!(editor.selected(), None);
    assert_eq!(editor.hover(), before, "the hover waits for the pointer");
    // Compact: a row per node.
    let screen = text(&draw(&mut app));
    assert!(screen.contains("@ rust-eng"), "{screen}");
    assert!(
        !screen.contains("\u{2554}"),
        "no cards at this level: {screen}"
    );
}
