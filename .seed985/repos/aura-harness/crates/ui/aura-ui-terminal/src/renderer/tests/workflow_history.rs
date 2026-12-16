//! An open workflow's right-hand panel: a standard side panel with
//! HISTORY, shown on open, and NODE tabs; each run a two-row list item
//! with its outcome icon from the kit; a run's detail with its steps and
//! a button back; and the wheel and the pointer over it.

use super::*;
use crate::app::{AgentsTab, HoverTarget, PanelLink, WorkflowPanel, WorkflowTab};
use crate::canvas::{AgentStep, Edge, Graph, Node, NodeKind, Run, RunStatus, RunStep, Trigger};
use crate::events::UiEvent;
use crate::renderer::workflow_panel::{
    BACK, COPY_SECRET, NO_NODE, NO_RUNS, OPEN_CHAT, REGENERATE_SECRET, SHOWN_ONCE,
};
use crate::{App, Icon, Pane, PaneTab, WorkflowGraph};
use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

/// 2024-01-02, a fixed day.
const DAY: u64 = 1_704_200_000_000;

fn step(node: &str, code: &str, status: RunStatus) -> RunStep {
    RunStep {
        node: node.to_string(),
        agent_code: code.to_string(),
        agent_id: format!("{node}-agent"),
        status,
        started_ms: DAY,
        ended_ms: Some(DAY + 65_000),
        inputs: "the PR list".to_string(),
        outputs: "2 reviews".to_string(),
    }
}

fn run(id: &str, ignition: &str, status: RunStatus) -> Run {
    Run {
        id: id.to_string(),
        ignition: ignition.to_string(),
        status,
        started_ms: DAY,
        ended_ms: Some(DAY + 125_000),
        steps: vec![
            step("review", "RUS12", RunStatus::Ok),
            step("write", "RES3", status),
        ],
    }
}

/// A schedule ignition, then `review` and `write`, with `runs`.
fn graph(runs: Vec<Run>) -> WorkflowGraph {
    let mut graph = Graph::new(Trigger::Schedule {
        cron: "0 9 * * *".to_string(),
    });
    for (id, x) in [("review", 34), ("write", 66)] {
        graph.nodes.push(Node {
            id: id.to_string(),
            kind: NodeKind::Agent(AgentStep {
                definition: "rust-engineer".to_string(),
                ..AgentStep::default()
            }),
            at: (x, 2),
        });
    }
    graph.edges.push(Edge {
        from: "review".to_string(),
        to: "write".to_string(),
    });
    WorkflowGraph {
        id: "wf1".to_string(),
        name: "PR review".to_string(),
        graph,
        runs,
    }
}

fn two_runs() -> Vec<Run> {
    vec![
        run("r2", "schedule", RunStatus::Ok),
        run("r1", "webhook", RunStatus::Failed),
    ]
}

/// WORKFLOWS in front with `workflow` open.
fn opened(workflow: WorkflowGraph) -> (App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (tx, rx) = tokio::sync::mpsc::channel(64);
    let mut app = App::new().with_event_sender(tx);
    app.select_pane_tab(PaneTab::Agents(AgentsTab::Workflows));
    app.open_workflow_graph(workflow);
    draw(&mut app);
    (app, rx)
}

fn draw(app: &mut App) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(160, 40);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &test_theme()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The right-hand panel's rows as drawn, each with its screen row.
fn panel(app: &mut App) -> (Vec<(u16, String)>, Buffer) {
    let buffer = draw(app);
    let area = app.areas.sandbox.expect("the panel is drawn");
    let rows = (area.top()..area.bottom())
        .map(|y| {
            let text = (area.left()..area.right())
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            (y, text)
        })
        .collect();
    (rows, buffer)
}

/// The panel's row holding `needle`: its place, screen row and text.
fn row_with(rows: &[(u16, String)], needle: &str) -> (usize, u16, String) {
    let found = rows
        .iter()
        .enumerate()
        .find(|(_, (_, t))| t.contains(needle));
    let Some((i, (y, text))) = found else {
        let all: Vec<_> = rows.iter().map(|(_, t)| t.as_str()).collect();
        panic!("{needle:?} not in the panel:\n{}", all.join("\n"));
    };
    (i, *y, text.clone())
}

/// The screen column of `needle` on panel row `line`.
fn column_of(app: &App, line: &str, needle: &str) -> u16 {
    let area = app.areas.sandbox.expect("the panel is drawn");
    let at = line
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} in {line}"));
    area.x + u16::try_from(line[..at].chars().count()).unwrap()
}

fn press(app: &mut App, (x, y): (u16, u16)) {
    mouse_at(app, MouseEventKind::Down(MouseButton::Left), (x, y));
}

/// Press on the cell of `needle` in the panel.
fn press_on(app: &mut App, needle: &str) {
    let (rows, _) = panel(app);
    let (_, y, line) = row_with(&rows, needle);
    let x = column_of(app, &line, needle);
    press(app, (x, y));
}

#[test]
fn the_bar_lists_history_then_node_and_history_is_shown_on_open() {
    let (mut app, _rx) = opened(graph(two_runs()));
    assert_eq!(app.workflow_tab(), Some(WorkflowTab::History));
    let (rows, _) = panel(&mut app);
    let (_, _, bar) = row_with(&rows, "HISTORY");
    assert!(bar.contains("NODE"), "{bar}");
    assert!(
        !rows.iter().any(|(_, r)| r.contains("RUNS")),
        "no old heading"
    );

    // A front end that draws the bars gets the same tabs.
    app.set_host_chrome(true);
    draw(&mut app);
    let side = app.pane_chrome().iter().find(|c| c.pane == Pane::Side);
    let side = side.expect("the panel's bar");
    let tabs = WorkflowTab::ALL.map(PaneTab::Workflow);
    assert_eq!(side.tabs, tabs);
    assert_eq!(side.active, Some(PaneTab::Workflow(WorkflowTab::History)));
}

#[test]
fn each_run_is_its_outcome_icon_ignition_and_duration_then_when_and_how() {
    let (mut app, _rx) = opened(graph(two_runs()));
    let (rows, buffer) = panel(&mut app);
    let colors = test_theme().colors;
    // The newest is the run the canvas shows, highlighted: its icon is in
    // the highlight's ink, the other's in its outcome's color.
    for (ignition, icon, color, word) in [
        (
            "schedule",
            Icon::Succeeded,
            colors.on_selection,
            "succeeded",
        ),
        ("webhook", Icon::Failed, colors.error, "failed"),
    ] {
        let (at, y, line) = row_with(&rows, ignition);
        let glyph = icon.fallback();
        let x = column_of(&app, &line, glyph);
        assert!(line.find(glyph) < line.find(ignition), "{line}");
        assert_eq!(buffer[(x, y)].fg, color, "{ignition}");
        assert!(
            line.trim_end_matches(['│', ' ']).ends_with("2m 05s"),
            "{line}"
        );
        let detail = &rows[at + 1].1;
        assert!(detail.contains(&format!("\u{b7} {word}")), "{detail}");
    }
    // Newest first, two rows each.
    let (newest, ..) = row_with(&rows, "schedule");
    let (older, ..) = row_with(&rows, "webhook");
    assert_eq!(older, newest + 2);
    assert!(rows.iter().all(|(_, r)| !r.contains('\u{25cf}')), "no dots");
}

#[test]
fn a_workflow_that_never_ran_says_so() {
    let (mut app, _rx) = opened(graph(Vec::new()));
    let (rows, _) = panel(&mut app);
    row_with(&rows, &NO_RUNS[..20]);
}

#[test]
fn the_pointer_lights_the_run_under_it() {
    let (mut app, _rx) = opened(graph(two_runs()));
    let (rows, buffer) = panel(&mut app);
    let (_, y, line) = row_with(&rows, "webhook");
    let x = column_of(&app, &line, "webhook");
    let before = buffer[(x, y)].bg;
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    assert_eq!(app.hover(), Some(HoverTarget::WorkflowRun(1)));
    let (_, buffer) = panel(&mut app);
    assert_ne!(buffer[(x, y)].bg, before, "lit");
    // Off the panel, onto the canvas, it goes out.
    let canvas = app.open_workflow_state().unwrap().editor.view.area;
    mouse_at(
        &mut app,
        MouseEventKind::Moved,
        (canvas.x + 1, canvas.y + 20),
    );
    assert_eq!(app.hover(), None);
}

#[test]
fn a_run_opens_its_detail_with_its_steps_and_goes_back() {
    let (mut app, mut rx) = opened(graph(two_runs()));
    press_on(&mut app, "webhook");
    assert_eq!(
        app.open_workflow_state().unwrap().panel,
        WorkflowPanel::Log { run: 1 }
    );
    assert_eq!(app.workflow_tab(), Some(WorkflowTab::History));
    let (rows, buffer) = panel(&mut app);
    let (_, _, back) = row_with(&rows, BACK);
    assert!(back.contains(Icon::Back.fallback()), "{back}");
    row_with(&rows, "Outcome");
    let (_, y, outcome) = row_with(&rows, "failed");
    assert!(outcome.contains("Outcome"), "{outcome}");
    let x = column_of(&app, &outcome, "failed");
    assert_eq!(buffer[(x, y)].fg, test_theme().colors.error);
    row_with(&rows, "Started by  webhook");
    row_with(&rows, "Duration    2m 05s");
    let (review, ..) = row_with(&rows, "RUS12 rust-engineer");
    let (write, _, line) = row_with(&rows, "RES3 rust-engineer");
    assert!(review < write, "in the order they ran");
    assert!(line.contains(Icon::Failed.fallback()), "{line}");
    row_with(&rows, "the PR list");

    while rx.try_recv().is_ok() {}
    press_on(&mut app, OPEN_CHAT);
    assert!(matches!(rx.try_recv(), Ok(UiEvent::SelectAgent(id)) if id == "review-agent"));

    press_on(&mut app, BACK);
    assert_eq!(
        app.open_workflow_state().unwrap().panel,
        WorkflowPanel::History
    );
    press_on(&mut app, "schedule");
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    assert_eq!(
        app.open_workflow_state().unwrap().panel,
        WorkflowPanel::History,
        "Esc goes back to the runs"
    );
}

#[test]
fn node_shows_its_empty_state_and_stays_while_the_pointer_moves() {
    let (mut app, _rx) = opened(graph(two_runs()));
    press_on(&mut app, "NODE");
    assert_eq!(app.workflow_tab(), Some(WorkflowTab::Node));
    let (rows, _) = panel(&mut app);
    row_with(&rows, &NO_NODE[..20]);
    let canvas = app.open_workflow_state().unwrap().editor.view.area;
    for dy in 0..5 {
        let at = (canvas.x + 2, canvas.y + 20 + dy);
        mouse_at(&mut app, MouseEventKind::Moved, at);
    }
    assert_eq!(
        app.workflow_tab(),
        Some(WorkflowTab::Node),
        "picked by hand"
    );
    app.select_pane_tab(PaneTab::Workflow(WorkflowTab::History));
    assert_eq!(app.workflow_tab(), Some(WorkflowTab::History));
}

#[test]
fn the_wheel_scrolls_the_runs_a_run_a_notch() {
    let runs = (0..30)
        .map(|n| run(&format!("r{n}"), &format!("run {n:02}"), RunStatus::Ok))
        .collect();
    let (mut app, _rx) = opened(graph(runs));
    let (rows, _) = panel(&mut app);
    let (_, y, _) = row_with(&rows, "run 00");
    mouse_at(&mut app, MouseEventKind::ScrollDown, (130, y));
    let (rows, _) = panel(&mut app);
    assert!(rows.iter().all(|(_, r)| !r.contains("run 00")), "scrolled");
    row_with(&rows, "run 01");
    // As a front end that scrolls the side panel in rows does.
    app.panel_wheel(Pane::Side, 3.0);
    let (rows, _) = panel(&mut app);
    assert_eq!(
        app.open_workflow_state().unwrap().panel_scroll,
        2,
        "a run a notch"
    );
    row_with(&rows, "run 02");
    assert_eq!(app.open_workflow_state().unwrap().selected_run, 0);
}

#[test]
fn the_runs_are_handed_to_a_front_end_that_draws_the_lists() {
    let (mut app, _rx) = opened(graph(two_runs()));
    app.set_host_panels(true);
    draw(&mut app);
    let tab = PaneTab::Workflow(WorkflowTab::History);
    assert!(app.pane_views().iter().any(|view| view.tab == tab));
    // The grid's rows are left blank for it; a press still lands on the
    // run in the cells under it.
    let rows = app.open_workflow_state().unwrap().panel_rows.unwrap();
    press(&mut app, (rows.x + 4, rows.y + 2));
    let panel = app.open_workflow_state().unwrap().panel;
    assert_eq!(panel, WorkflowPanel::Log { run: 1 });
    draw(&mut app);
    let links = &app.open_workflow_state().unwrap().links;
    assert_eq!(links.first().map(|(_, link)| link), Some(&PanelLink::Back));
}

#[test]
fn node_shows_a_webhooks_secret_once_with_its_buttons() {
    let mut workflow = graph(Vec::new());
    workflow.graph.nodes[0].kind = NodeKind::Ignition(Trigger::Webhook {
        path: "/deploy".to_string(),
    });
    let (mut app, _rx) = opened(workflow);
    let open = app.open_workflow_mut().unwrap();
    open.editor.select(Some(crate::canvas::Selected::Node(0)));
    open.secret = Some(crate::WebhookSecret {
        url: "http://127.0.0.1:7810/hooks/h1".to_string(),
        secret: "whsec_one".to_string(),
    });
    app.select_pane_tab(PaneTab::Workflow(WorkflowTab::Node));
    let (rows, _) = panel(&mut app);
    row_with(&rows, "WEBHOOK");
    row_with(&rows, "Secret     whsec_one");
    row_with(&rows, &SHOWN_ONCE[..20]);
    let (_, y, line) = row_with(&rows, COPY_SECRET);
    row_with(&rows, REGENERATE_SECRET);
    let x = column_of(&app, &line, COPY_SECRET);
    let links = &app.open_workflow_state().unwrap().links;
    let (at, link) = links.first().cloned().unwrap();
    assert_eq!(link, PanelLink::CopySecret);
    assert!(at.y == y && at.x <= x && x < at.right(), "{at:?} {x},{y}");
    mouse_at(&mut app, MouseEventKind::Moved, (x, y));
    assert_eq!(app.hover(), Some(HoverTarget::WorkflowLink(0)));
    assert!(app.hovers_link(), "a hand over it on the desktop");
}
