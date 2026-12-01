//! The WORKFLOWS tab: two rows per workflow, the pinned "+ New
//! workflow", the open workflow in the main area, and the wheel.

use super::*;
use crate::app::AgentsTab;
use crate::events::{WorkflowIgnition, WorkflowRun, WorkflowRunStatus, WorkflowView};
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

#[test]
fn each_workflow_is_a_name_row_and_a_detail_row() {
    let mut app = workflows_app(views());
    let rows = render_rows(&mut app, 200);
    let nightly = line_with(&rows, "nightly");
    assert!(
        rows[nightly].contains("schedule · every 1h"),
        "{}",
        rows[nightly]
    );
    assert!(
        rows[nightly].contains('—'),
        "no next run: {}",
        rows[nightly]
    );
    let detail = &rows[nightly + 1];
    assert!(
        detail.contains("last run ok · 5 minutes ago · 7 nodes"),
        "{detail}"
    );
    let deploy = line_with(&rows, "deploy");
    assert_eq!(deploy, nightly + 2, "two rows each");
    assert!(rows[deploy].contains("webhook"));
    assert!(
        rows[deploy + 1].contains("never run · 1 node"),
        "{}",
        rows[deploy + 1]
    );
    let broken = line_with(&rows, "broken");
    assert!(
        rows[broken + 1].contains("last run failed · 3 h ago"),
        "{}",
        rows[broken + 1]
    );
    assert!(line_with(&rows, "New workflow") > broken);

    // The dots: enabled, disabled (hollow) and failed.
    let buffer = render_buffer(&mut app, 200);
    let colors = test_theme().colors;
    let dot = |name: &str, glyph: &str| {
        let row = row_of(&buffer, name);
        let (column, _) = find_cell(&buffer, row, glyph).expect(glyph);
        buffer[(column, row)].fg
    };
    assert_eq!(dot("nightly", "●"), colors.success);
    assert_eq!(dot("deploy", "○"), colors.muted);
    assert_eq!(dot("broken", "●"), colors.error);
}

#[test]
fn a_scheduled_run_today_shows_its_time() {
    let mut rows = views();
    rows[0].next_run_ms = Some(now_ms() + 60_000);
    let next = chrono::DateTime::from_timestamp_millis(i64::try_from(now_ms() + 60_000).unwrap())
        .unwrap()
        .with_timezone(&chrono::Local);
    let mut app = workflows_app(rows);
    let rows = render_rows(&mut app, 200);
    let line = &rows[line_with(&rows, "nightly")];
    if next.date_naive() == chrono::Local::now().date_naive() {
        let shown = format!("next {}", next.format("%H:%M"));
        assert!(line.contains(&shown), "{line}");
    } else {
        assert!(line.contains("next "), "{line}");
    }
}

#[test]
fn an_open_workflow_takes_the_main_area() {
    use crossterm::event::MouseButton;

    let mut app = workflows_app(views());
    let rows = render_rows(&mut app, 200);
    assert!(rows
        .iter()
        .any(|row| row.contains("Pick a workflow on the left")));
    let buffer = render_buffer(&mut app, 200);
    let row = row_of(&buffer, "nightly");
    mouse_at(&mut app, MouseEventKind::Down(MouseButton::Left), (5, row));
    let rows = render_rows(&mut app, 200);
    assert!(rows.iter().any(|row| row.contains("Opening its canvas…")));
    assert!(rows.iter().any(|row| row.contains("nightly")), "its row");
    assert!(
        rows.iter().any(|row| row.contains("│ NIGHTLY ")),
        "the main area's title"
    );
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
    let buffer = render_buffer(&mut app, 200);
    let row = row_of(&buffer, "flow 00");
    for _ in 0..5 {
        mouse_at(&mut app, MouseEventKind::ScrollDown, (5, row));
    }
    let rows = render_rows(&mut app, 200);
    assert!(rows.iter().all(|r| !r.contains("flow 00")), "scrolled");
    assert_eq!(app.selected_workflow(), 0, "the highlight stays");
    app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::empty()));
    let rows = render_rows(&mut app, 200);
    assert!(
        rows.iter().all(|r| !r.contains("flow 00")),
        "a key leaves it where the wheel put it"
    );
    assert_eq!(app.selected_workflow(), 0);
}
