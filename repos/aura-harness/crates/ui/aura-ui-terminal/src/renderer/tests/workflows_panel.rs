//! The WORKFLOWS tab: its search row, two rows per workflow, the first
//! one open in the main area, kept while another app is in front, and
//! the wheel.

use super::*;
use crate::app::AgentsTab;
use crate::events::{WorkflowIgnition, WorkflowRun, WorkflowRunStatus, WorkflowView};
use crate::PaneTab;
use aura_core_types::time::now_ms;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEventKind};

pub(super) fn views() -> Vec<WorkflowView> {
    vec![
        WorkflowView {
            id: "wf-1".to_string(),
            name: "nightly".to_string(),
            enabled: true,
            ignition: WorkflowIgnition::Schedule,
            ignition_label: "every 1h".to_string(),
            last_run: Some(WorkflowRun {
                status: WorkflowRunStatus::Ok,
                at_ms: now_ms() - 5 * 60_000,
            }),
            nodes: 7,
            ..WorkflowView::default()
        },
        WorkflowView {
            id: "wf-2".to_string(),
            name: "deploy".to_string(),
            ignition: WorkflowIgnition::Webhook,
            nodes: 1,
            ..WorkflowView::default()
        },
        WorkflowView {
            id: "wf-3".to_string(),
            name: "broken".to_string(),
            enabled: true,
            ignition: WorkflowIgnition::Event,
            last_run: Some(WorkflowRun {
                status: WorkflowRunStatus::Failed,
                at_ms: now_ms() - 3 * 3_600_000,
            }),
            ..WorkflowView::default()
        },
    ]
}

pub(super) fn workflows_app(rows: Vec<WorkflowView>) -> crate::App {
    let mut app = crate::App::new();
    app.handle_key(KeyEvent::new(KeyCode::Char('7'), KeyModifiers::ALT));
    assert_eq!(app.agents_tab(), AgentsTab::Workflows);
    app.show_workflow_rows(rows);
    app
}

/// Draw the screen; the agents panel's rows as drawn, each with the
/// screen row it is on, and the whole buffer.
fn list_lines(app: &mut crate::App) -> (Vec<(u16, String)>, ratatui::buffer::Buffer) {
    let buffer = render_buffer(app, 200);
    let area = app.areas.swarm.expect("the agents panel is drawn");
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

/// The agents panel's row holding `needle`: its index among the
/// panel's rows, its screen row and its text.
fn list_line(rows: &[(u16, String)], needle: &str) -> (usize, u16, String) {
    let found = rows
        .iter()
        .enumerate()
        .find(|(_, (_, text))| text.contains(needle));
    let Some((i, (y, text))) = found else {
        panic!("{needle:?} not in the list");
    };
    (i, *y, text.clone())
}

#[test]
fn each_workflow_is_its_name_and_node_count_then_its_last_run() {
    let mut app = workflows_app(views());
    let (rows, buffer) = list_lines(&mut app);
    let (nightly, _, line) = list_line(&rows, "nightly");
    assert!(
        line.trim_end_matches(['│', ' ']).ends_with("7 nodes"),
        "at the right: {line}"
    );
    assert!(!line.contains("schedule"), "no ignition: {line}");
    let detail = &rows[nightly + 1].1;
    assert!(detail.contains("last run ok · 5 minutes ago"), "{detail}");
    assert!(!detail.contains("nodes"), "{detail}");
    let (deploy, _, line) = list_line(&rows, "deploy");
    assert_eq!(deploy, nightly + 2, "two rows each");
    assert!(
        line.trim_end_matches(['│', ' ']).ends_with("1 node"),
        "{line}"
    );
    assert!(!line.contains("webhook"), "{line}");
    let never = rows[deploy + 1].1.trim_end_matches(['│', ' ']);
    assert!(never.ends_with("never run"), "{never}");
    let (broken, _, line) = list_line(&rows, "broken");
    assert!(
        line.trim_end_matches(['│', ' ']).ends_with("0 nodes"),
        "{line}"
    );
    let failed = &rows[broken + 1].1;
    assert!(failed.contains("last run failed · 3 h ago"), "{failed}");
    assert!(list_line(&rows, "Search workflows").0 < nightly);

    // The dots: enabled, disabled (hollow) and failed, on rows not lit.
    let colors = test_theme().colors;
    let dot = |(rows, buffer): &(Vec<(u16, String)>, ratatui::buffer::Buffer),
               name: &str,
               glyph: &str| {
        let (_, row, _) = list_line(rows, name);
        let (column, _) = find_cell(buffer, row, glyph).expect(glyph);
        buffer[(column, row)].fg
    };
    let drawn = (rows, buffer);
    assert_eq!(dot(&drawn, "deploy", "○"), colors.muted);
    assert_eq!(dot(&drawn, "broken", "●"), colors.error);
    app.open_workflow("wf-2");
    assert_eq!(dot(&list_lines(&mut app), "nightly", "●"), colors.success);
}

#[test]
fn the_first_workflow_opens_with_the_app_and_its_row_is_lit() {
    let mut app = workflows_app(views());
    assert_eq!(app.open_workflow_id(), Some("wf-1"));
    let (rows, buffer) = list_lines(&mut app);
    let bg = |name: &str| {
        let (_, row, _) = list_line(&rows, name);
        let (column, _) = find_cell(&buffer, row, name).expect(name);
        buffer[(column, row)].bg
    };
    assert_ne!(bg("nightly"), bg("deploy"), "the open one is lit");
    let screen = render_rows(&mut app, 200);
    assert!(
        screen.iter().all(|r| !r.contains("Pick a workflow")),
        "nothing to pick: {}",
        screen.join("\n")
    );
    assert!(screen.iter().any(|row| row.contains("Opening its canvas…")));
}

#[test]
fn the_main_area_says_what_starts_it_and_when_it_runs_next() {
    let mut rows = views();
    rows[0].next_run_ms = Some(now_ms() + 60_000);
    let next = chrono::DateTime::from_timestamp_millis(i64::try_from(now_ms() + 60_000).unwrap())
        .unwrap()
        .with_timezone(&chrono::Local);
    let mut app = workflows_app(rows);
    let rows = render_rows(&mut app, 200);
    let line = &rows[line_with(&rows, "schedule · every 1h")];
    if next.date_naive() == chrono::Local::now().date_naive() {
        let shown = format!("next {}", next.format("%H:%M"));
        assert!(line.contains(&shown), "{line}");
    } else {
        assert!(line.contains("next "), "{line}");
    }
    assert!(
        rows.iter()
            .any(|row| row.contains("last run ok · 5 minutes ago · 7 nodes")),
        "{}",
        rows.join("\n")
    );
}

#[test]
fn a_click_on_another_workflow_takes_the_main_area() {
    use crossterm::event::MouseButton;

    let mut app = workflows_app(views());
    let (rows, _) = list_lines(&mut app);
    let (_, row, _) = list_line(&rows, "deploy");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), (5, row));
    assert_eq!(app.open_workflow_id(), Some("wf-2"));
    let rows = render_rows(&mut app, 200);
    assert!(rows.iter().any(|row| row.contains("Opening its canvas…")));
    assert!(
        rows.iter().any(|row| row.contains("│ DEPLOY ")),
        "the main area's title"
    );
}

#[test]
fn another_app_hides_the_open_workflow_until_workflows_comes_back() {
    let mut app = workflows_app(views());
    app.open_workflow_graph(crate::app::workflow::WorkflowGraph {
        id: "wf-1".to_string(),
        name: "nightly".to_string(),
        graph: crate::canvas::Graph::new(crate::canvas::Trigger::Schedule {
            cron: "0 9 * * *".to_string(),
        }),
        runs: Vec::new(),
    });
    let runs = |rows: &[String]| {
        let said = crate::renderer::workflow_panel::NO_RUNS;
        rows.iter().any(|row| row.contains(&said[..20]))
    };
    assert!(runs(&render_rows(&mut app, 200)), "its runs beside it");

    app.select_pane_tab(PaneTab::Agents(AgentsTab::Channels));
    let rows = render_rows(&mut app, 200);
    assert!(!runs(&rows), "CHANNELS in front: {}", rows.join("\n"));
    assert!(
        rows.iter().any(|row| row.contains("No channels yet")),
        "{}",
        rows.join("\n")
    );

    app.select_pane_tab(PaneTab::Agents(AgentsTab::Workflows));
    assert!(runs(&render_rows(&mut app, 200)), "as it was left");
    assert_eq!(app.open_workflow_graph_id(), Some("wf-1"));
}

#[test]
fn the_wheel_scrolls_workflows_without_moving_the_highlight() {
    let rows: Vec<WorkflowView> = (0..40)
        .map(|n| WorkflowView {
            id: format!("wf-{n}"),
            name: format!("flow {n:02}"),
            ..WorkflowView::default()
        })
        .collect();
    let mut app = workflows_app(rows);
    let (rows, _) = list_lines(&mut app);
    let (_, row, _) = list_line(&rows, "flow 00");
    for _ in 0..5 {
        mouse_at(&mut app, MouseEventKind::ScrollDown, (5, row));
    }
    let (rows, _) = list_lines(&mut app);
    assert!(rows.iter().all(|(_, r)| !r.contains("flow 00")), "scrolled");
    assert_eq!(app.selected_workflow(), 0, "the highlight stays");
    app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::empty()));
    let (rows, _) = list_lines(&mut app);
    assert!(
        rows.iter().all(|(_, r)| !r.contains("flow 00")),
        "a key leaves it where the wheel put it"
    );
    assert_eq!(app.selected_workflow(), 0);
}
