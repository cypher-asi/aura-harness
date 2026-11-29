//! The WORKFLOWS app: its keys, prompts and what they send.

use super::*;
use crate::app::{AgentsTab, AppState, PanelFocus};
use crate::events::{UiCommand, WorkflowIgnition, WorkflowRun, WorkflowRunStatus};
use crossterm::event::KeyModifiers;
use tokio::sync::mpsc;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::empty())
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
}

pub(crate) fn views() -> Vec<WorkflowView> {
    vec![
        WorkflowView {
            id: "wf-1".to_string(),
            name: "nightly".to_string(),
            enabled: true,
            ignition: WorkflowIgnition::Schedule,
            ignition_label: "every 1h".to_string(),
            last_run: Some(WorkflowRun {
                status: WorkflowRunStatus::Ok,
                at_ms: 1_700_000_000_000,
            }),
            nodes: 7,
            ..WorkflowView::default()
        },
        WorkflowView {
            id: "wf-2".to_string(),
            name: "deploy".to_string(),
            ignition: WorkflowIgnition::Webhook,
            nodes: 3,
            ..WorkflowView::default()
        },
    ]
}

/// WORKFLOWS in front and focused, listing [`views`], with the refresh
/// it asked for on the way taken off `rx`.
fn workflows_app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Workflows);
    app.focus = PanelFocus::Swarm;
    app.process_command(UiCommand::SetWorkflows(views()));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::Workflow {
            action: WorkflowAction::Refresh,
            ..
        })
    ));
    (app, rx)
}

/// The next list action sent, past the requests opening a workflow's
/// canvas sends (`app::workflow`).
fn sent(rx: &mut mpsc::Receiver<UiEvent>) -> Option<(String, WorkflowAction)> {
    loop {
        match rx.try_recv() {
            Ok(UiEvent::Workflow { id, action }) => return Some((id, action)),
            Ok(UiEvent::WorkflowRequest(_)) => {}
            Ok(other) => panic!("not a workflow action: {other:?}"),
            Err(_) => return None,
        }
    }
}

#[test]
fn showing_the_tab_asks_for_the_list() {
    let (app, _rx) = workflows_app();
    assert_eq!(app.workflows().len(), 2);
    assert!(app.workflows_loaded());
}

#[test]
fn each_key_sends_its_action_for_the_highlighted_workflow() {
    let (mut app, mut rx) = workflows_app();
    app.handle_key(key(KeyCode::Char('e')));
    let disable = WorkflowAction::SetEnabled { enabled: false };
    assert_eq!(sent(&mut rx), Some(("wf-1".to_string(), disable)));
    app.handle_key(key(KeyCode::Char('g')));
    assert_eq!(
        sent(&mut rx),
        Some(("wf-1".to_string(), WorkflowAction::RunNow))
    );
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Char('c')));
    assert_eq!(
        sent(&mut rx),
        Some(("wf-2".to_string(), WorkflowAction::Duplicate))
    );
    app.handle_key(key(KeyCode::Char('e')));
    let enable = WorkflowAction::SetEnabled { enabled: true };
    assert_eq!(sent(&mut rx), Some(("wf-2".to_string(), enable)));
    assert_eq!(sent(&mut rx), None);
}

#[test]
fn create_and_rename_ask_for_a_name_on_the_input_line() {
    let (mut app, mut rx) = workflows_app();
    app.handle_key(key(KeyCode::Char('n')));
    assert_eq!(app.chat_state, AppState::WorkflowInput);
    assert_eq!(app.workflow_prompt(), "New workflow name: ");
    type_text(&mut app, "lint");
    app.handle_key(key(KeyCode::Enter));
    let create = WorkflowAction::Create {
        name: "lint".to_string(),
    };
    assert_eq!(sent(&mut rx), Some((String::new(), create)));
    assert_eq!(app.chat_state, AppState::Idle);

    app.handle_key(key(KeyCode::Char('r')));
    assert_eq!(app.workflow_prompt(), "Rename \"nightly\" to: ");
    assert_eq!(app.input.text, "nightly", "the old name to edit");
    app.handle_key(key(KeyCode::Backspace));
    app.handle_key(key(KeyCode::Enter));
    let rename = WorkflowAction::Rename {
        name: "nightl".to_string(),
    };
    assert_eq!(sent(&mut rx), Some(("wf-1".to_string(), rename)));
}

#[test]
fn delete_sends_nothing_until_the_user_says_yes() {
    let (mut app, mut rx) = workflows_app();
    app.open_workflow("wf-1");
    app.handle_key(key(KeyCode::Char('x')));
    assert_eq!(app.workflow_prompt(), "Delete \"nightly\"? y/N ");
    assert_eq!(sent(&mut rx), None, "only asked so far");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.chat_state, AppState::Idle);
    assert_eq!(sent(&mut rx), None, "Esc keeps it");

    app.handle_key(key(KeyCode::Char('x')));
    type_text(&mut app, "n");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(sent(&mut rx), None, "n keeps it");

    app.handle_key(key(KeyCode::Delete));
    type_text(&mut app, "y");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        sent(&mut rx),
        Some(("wf-1".to_string(), WorkflowAction::Delete))
    );
    assert_eq!(app.open_workflow_id(), None, "it closes in the main area");
}

#[test]
fn enter_opens_the_workflow_in_the_main_area() {
    let (mut app, mut rx) = workflows_app();
    assert!(!app.workflow_draws_center());
    assert!(app.app_empty());
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.open_workflow_id(), Some("wf-2"));
    assert!(app.workflow_draws_center());
    assert!(app.no_agent_on_screen());
    assert!(!app.app_empty());
    assert_eq!(
        app.app_chat_title(),
        Some(("deploy".to_string(), "webhook · 3 nodes".to_string()))
    );
    assert_eq!(sent(&mut rx), None);
    // Gone from the list, it closes.
    app.process_command(UiCommand::SetWorkflows(vec![views().remove(0)]));
    assert!(!app.workflow_draws_center());
}

#[test]
fn enter_on_new_workflow_asks_for_a_name() {
    let (mut app, _rx) = workflows_app();
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Down));
    assert_eq!(app.selected_workflow(), 2, "+ New workflow");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(app.chat_state, AppState::WorkflowInput);
}

#[test]
fn the_highlight_follows_its_workflow_when_the_list_changes() {
    let (mut app, _rx) = workflows_app();
    app.handle_key(key(KeyCode::Down));
    let mut rows = views();
    rows.reverse();
    app.process_command(UiCommand::SetWorkflows(rows));
    assert_eq!(app.selected_workflow(), 0, "deploy moved to the top");
}

#[test]
fn a_notice_shows_what_an_action_said() {
    let (mut app, _rx) = workflows_app();
    app.process_command(UiCommand::WorkflowNotice(Err(
        "Workflows can't run yet".to_string()
    )));
    let (text, kind) = app.notifications.current.clone().unwrap();
    assert_eq!(text, "Workflows can't run yet");
    assert_eq!(kind, NotificationType::Error);
}
