//! The WORKFLOWS app: its keys, prompts and what they send.

use super::*;
use crate::app::{AgentsTab, AppState, PanelFocus};
use crate::events::{
    IgnitionKind, IgnitionSummary, UiCommand, WorkflowIgnition, WorkflowRun, WorkflowRunStatus,
    WorkflowSummary, WorkflowUpdate,
};
use aura_core_workflows::{RunStatus, RunSummary, WorkflowId};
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

/// The store's summaries of [`views`]' two workflows.
fn summaries() -> Vec<WorkflowSummary> {
    let summary = |id: &str, name: &str, kind, label: &str, nodes| WorkflowSummary {
        id: WorkflowId::new(id).unwrap(),
        name: name.to_string(),
        description: String::new(),
        enabled: false,
        ignition: IgnitionSummary {
            kind,
            label: label.to_string(),
        },
        nodes,
        last_run: None,
        next_fire_at_ms: None,
    };
    let mut nightly = summary("wf-1", "nightly", IgnitionKind::Schedule, "every 1h", 7);
    nightly.enabled = true;
    nightly.last_run = Some(RunSummary {
        run_id: aura_core_workflows::RunId::new("run-1").unwrap(),
        workflow_id: nightly.id.clone(),
        version: aura_core_workflows::WorkflowVersion(1),
        fired_by: aura_core_workflows::IgnitionFireKind::Schedule,
        status: RunStatus::Succeeded,
        started_at_ms: 1_699_999_990_000,
        ended_at_ms: Some(1_700_000_000_000),
        cost_usd: None,
    });
    let deploy = summary("wf-2", "deploy", IgnitionKind::Webhook, "", 3);
    vec![nightly, deploy]
}

/// WORKFLOWS in front and focused, listing the store's [`summaries`], with
/// the list it asked for on the way taken off `rx`.
fn workflows_app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Workflows);
    app.focus = PanelFocus::Swarm;
    assert_eq!(sent(&mut rx), Some(WorkflowRequest::List));
    list(&mut app, summaries());
    (app, rx)
}

/// The store sends `list`.
fn list(app: &mut App, list: Vec<WorkflowSummary>) {
    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::SetList(list)));
}

/// The next request sent to the store, past those that open a workflow's
/// canvas (`app::workflow`).
fn sent(rx: &mut mpsc::Receiver<UiEvent>) -> Option<WorkflowRequest> {
    loop {
        match rx.try_recv() {
            Ok(UiEvent::WorkflowRequest(
                WorkflowRequest::Open(_) | WorkflowRequest::History { .. },
            )) => {}
            Ok(UiEvent::WorkflowRequest(request)) => return Some(request),
            Ok(other) => panic!("not a workflow request: {other:?}"),
            Err(_) => return None,
        }
    }
}

fn id(id: &str) -> WorkflowId {
    WorkflowId::new(id).unwrap()
}

#[test]
fn showing_the_tab_asks_for_the_list() {
    let (app, _rx) = workflows_app();
    assert_eq!(app.workflows().len(), 2);
    assert!(app.workflows_loaded());
    // As the store said: a schedule run that ended, a webhook never run.
    assert_eq!(app.workflows(), views().as_slice());
}

#[test]
fn each_key_sends_its_action_for_the_highlighted_workflow() {
    let (mut app, mut rx) = workflows_app();
    app.handle_key(key(KeyCode::Char('e')));
    let disable = WorkflowRequest::SetEnabled {
        id: id("wf-1"),
        enabled: false,
    };
    assert_eq!(sent(&mut rx), Some(disable));
    app.handle_key(key(KeyCode::Char('g')));
    let run = WorkflowRequest::RunNow {
        id: id("wf-1"),
        payload: None,
    };
    assert_eq!(sent(&mut rx), Some(run));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Char('c')));
    assert_eq!(sent(&mut rx), Some(WorkflowRequest::Duplicate(id("wf-2"))));
    app.handle_key(key(KeyCode::Char('e')));
    let enable = WorkflowRequest::SetEnabled {
        id: id("wf-2"),
        enabled: true,
    };
    assert_eq!(sent(&mut rx), Some(enable));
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
    let create = WorkflowRequest::Create {
        name: "lint".to_string(),
    };
    assert_eq!(sent(&mut rx), Some(create));
    assert_eq!(app.chat_state, AppState::Idle);

    app.handle_key(key(KeyCode::Char('r')));
    assert_eq!(app.workflow_prompt(), "Rename \"nightly\" to: ");
    assert_eq!(app.input.text, "nightly", "the old name to edit");
    app.handle_key(key(KeyCode::Backspace));
    app.handle_key(key(KeyCode::Enter));
    let rename = WorkflowRequest::Rename {
        id: id("wf-1"),
        name: "nightl".to_string(),
        description: None,
    };
    assert_eq!(sent(&mut rx), Some(rename));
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
    assert_eq!(sent(&mut rx), Some(WorkflowRequest::Delete(id("wf-1"))));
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
    list(&mut app, vec![summaries().remove(0)]);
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
    let mut rows = summaries();
    rows.reverse();
    list(&mut app, rows);
    assert_eq!(app.selected_workflow(), 0, "deploy moved to the top");
}

#[test]
fn a_refused_request_shows_why() {
    let (mut app, _rx) = workflows_app();
    let failed = WorkflowUpdate::ActionFailed {
        id: Some(id("wf-1")),
        message: "A workflow that can't run can't be enabled".to_string(),
    };
    app.process_command(UiCommand::WorkflowUpdate(failed));
    let (text, kind) = app.notifications.current.clone().unwrap();
    assert_eq!(text, "A workflow that can't run can't be enabled");
    assert_eq!(kind, NotificationType::Error);
}

#[test]
fn a_new_workflow_is_highlighted_once_listed() {
    let (mut app, _rx) = workflows_app();
    let made = WorkflowUpdate::Created { id: id("wf-3") };
    app.process_command(UiCommand::WorkflowUpdate(made));
    let mut rows = summaries();
    let mut third = rows[1].clone();
    third.id = id("wf-3");
    third.name = "lint".to_string();
    rows.push(third);
    list(&mut app, rows);
    assert_eq!(app.selected_workflow(), 2, "on the new one");
}

#[test]
fn a_run_marks_its_row_running_until_it_ends() {
    let (mut app, _rx) = workflows_app();
    let mut run = summaries()[0].last_run.clone().unwrap();
    run.status = RunStatus::Running;
    run.ended_at_ms = None;
    let started = WorkflowUpdate::RunChanged(run.clone());
    app.process_command(UiCommand::WorkflowUpdate(started));
    assert!(app.workflows()[0].running);
    run.status = RunStatus::Failed;
    run.ended_at_ms = Some(1_700_000_100_000);
    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::RunChanged(run)));
    assert!(!app.workflows()[0].running);
}
