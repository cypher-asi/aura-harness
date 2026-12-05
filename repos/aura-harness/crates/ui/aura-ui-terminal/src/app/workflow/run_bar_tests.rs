//! The run bar: Run starts the workflow and says "Starting…" until its
//! run comes, "Running" with Stop while it goes, then how it ended; a
//! start the core refuses says "Failed" and why.

use super::sync_tests::{opened, requests};
use super::tests::{draw, text};
use crate::app::App;
use crate::canvas::RunStatus;
use crate::events::{UiCommand, UiEvent, WorkflowRequest, WorkflowUpdate};
use crate::Icon;
use aura_core_workflows as core;
use crossterm::event::{KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use tokio::sync::mpsc;

fn opened_drawn() -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, mut rx) = opened();
    draw(&mut app);
    requests(&mut rx);
    (app, rx)
}

/// The canvas's top row as drawn.
fn bar(app: &mut App) -> String {
    let buffer = draw(app);
    let top = app.open_workflow_state().unwrap().editor.view.area.y;
    text(&buffer)
        .lines()
        .nth(usize::from(top))
        .unwrap_or_default()
        .to_string()
}

fn click_button(app: &mut App) {
    let button = app.open_workflow_state().unwrap().tools.run_bar.button;
    let button = button.expect("the button is drawn");
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: button.x + 1,
        row: button.y,
        modifiers: KeyModifiers::NONE,
    });
}

fn run(status: core::RunStatus) -> UiCommand {
    UiCommand::WorkflowUpdate(WorkflowUpdate::RunChanged(core::RunSummary {
        run_id: "r-1".to_string().try_into().unwrap(),
        workflow_id: "wf-1".to_string().try_into().unwrap(),
        version: core::WorkflowVersion(4),
        fired_by: core::IgnitionFireKind::Manual,
        status,
        started_at_ms: 1_000,
        ended_at_ms: None,
        cost_usd: None,
    }))
}

#[test]
fn the_bar_shows_the_run_button_from_the_kit() {
    let (mut app, _rx) = opened_drawn();
    let row = bar(&mut app);
    assert!(row.contains("Run"), "{row}");
    assert!(row.contains(Icon::Play.fallback()), "{row}");
    assert!(!row.contains("Running"), "no run yet: {row}");
}

#[test]
fn run_starts_it_then_the_bar_follows_the_run_and_stop_cancels_it() {
    let (mut app, mut rx) = opened_drawn();
    click_button(&mut app);
    let sent = requests(&mut rx);
    assert!(
        matches!(&sent[..], [WorkflowRequest::RunNow { id, payload: None }] if id.as_str() == "wf-1"),
        "{sent:?}"
    );
    let row = bar(&mut app);
    assert!(row.contains("Starting\u{2026}"), "{row}");
    assert!(row.contains(RunStatus::Pending.icon().fallback()), "{row}");

    app.process_command(run(core::RunStatus::Running));
    let row = bar(&mut app);
    assert!(row.contains("Running"), "{row}");
    assert!(row.contains("Stop"), "{row}");
    assert!(row.contains(Icon::InProgress.fallback()), "{row}");
    assert_eq!(app.open_workflow_state().unwrap().selected_run, 0);

    click_button(&mut app);
    let sent = requests(&mut rx);
    assert!(
        matches!(&sent[..], [WorkflowRequest::CancelRun(run)] if run.as_str() == "r-1"),
        "{sent:?}"
    );

    app.process_command(run(core::RunStatus::Succeeded));
    let row = bar(&mut app);
    assert!(row.contains("Succeeded"), "{row}");
    assert!(row.contains(Icon::Succeeded.fallback()), "{row}");
    assert!(row.contains("Run") && !row.contains("Stop"), "{row}");
}

#[test]
fn a_refused_start_says_failed_and_why() {
    let (mut app, _rx) = opened_drawn();
    click_button(&mut app);
    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::ActionFailed {
        id: Some("wf-1".to_string().try_into().unwrap()),
        message: "nightly can't run yet: no agent".to_string(),
    }));
    let row = bar(&mut app);
    assert!(row.contains("Failed"), "{row}");
    assert!(row.contains(Icon::Failed.fallback()), "{row}");
    assert!(row.contains("can't run yet"), "the notice: {row}");
}

#[test]
fn the_button_lights_under_the_pointer() {
    let (mut app, _rx) = opened_drawn();
    let button = app
        .open_workflow_state()
        .unwrap()
        .tools
        .run_bar
        .button
        .unwrap();
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Moved,
        column: button.x,
        row: button.y,
        modifiers: KeyModifiers::NONE,
    });
    assert!(app.open_workflow_state().unwrap().tools.run_bar.hovered);
    let buffer = draw(&mut app);
    let theme = crate::Theme::cyber();
    let lit = crate::design::button_hover(&theme).bg;
    assert_eq!(buffer[(button.x, button.y)].style().bg, lit);
}
