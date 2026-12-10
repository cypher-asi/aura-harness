//! The WORKFLOWS app: its rows, their menu, the prompts and what they
//! send.

use super::*;
use crate::app::{AgentsTab, AppState, Pane};
use crate::events::{
    IgnitionKind, IgnitionSummary, UiCommand, WorkflowIgnition, WorkflowRun, WorkflowRunStatus,
    WorkflowSummary, WorkflowUpdate,
};
use aura_core_workflows::{RunStatus, RunSummary, WorkflowId};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tokio::sync::mpsc;

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::empty())
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
}

/// When `nightly` last ran: Nov 14 2023, 22:13:20 on the reader's clock.
fn last_run_ms() -> u64 {
    crate::wall_clock::local_ms(2023, 11, 14, (22, 13, 20))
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
                at_ms: last_run_ms(),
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
        started_at_ms: last_run_ms() - 10_000,
        ended_at_ms: Some(last_run_ms()),
        cost_usd: None,
    });
    let deploy = summary("wf-2", "deploy", IgnitionKind::Webhook, "", 3);
    vec![nightly, deploy]
}

/// Where the tests lay the workflows out, two rows each.
const ROWS: Rect = Rect::new(1, 4, 40, 10);

/// Where the tests lay the search row's "+" out.
const NEW_ROW: Rect = Rect::new(1, 14, 40, 1);

/// WORKFLOWS in front, its rows laid out, listing the store's
/// [`summaries`], with the list it asked for on the way taken off `rx`.
fn workflows_app() -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    app.show_agents_tab(AgentsTab::Workflows);
    app.set_workflow_areas(ROWS, NEW_ROW);
    assert_eq!(sent(&mut rx), Some(WorkflowRequest::List));
    list(&mut app, summaries());
    (app, rx)
}

/// The screen cell of row `index`; the list's length is the search row's "+".
fn cell(app: &App, index: usize) -> (u16, u16) {
    if index == app.workflows().len() {
        return (NEW_ROW.x + 1, NEW_ROW.y);
    }
    let row = u16::try_from(index * WORKFLOW_ROWS).unwrap();
    (ROWS.x + 1, ROWS.y + row)
}

/// Click row `index`.
fn click(app: &mut App, index: usize) {
    let (column, row) = cell(app, index);
    app.click_workflow_row(column, row);
}

/// Pick `item` of workflow `index`'s menu.
fn pick(app: &mut App, index: usize, item: MenuItem) {
    let (column, row) = cell(app, index);
    assert!(app.open_row_menu(Pane::Agents, column, row));
    app.pick_menu_item(item);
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
fn each_menu_item_sends_its_action_for_its_workflow() {
    let (mut app, mut rx) = workflows_app();
    pick(&mut app, 0, MenuItem::Enable);
    let disable = WorkflowRequest::SetEnabled {
        id: id("wf-1"),
        enabled: false,
    };
    assert_eq!(sent(&mut rx), Some(disable));
    pick(&mut app, 0, MenuItem::RunNow);
    let run = WorkflowRequest::RunNow {
        id: id("wf-1"),
        payload: None,
    };
    assert_eq!(sent(&mut rx), Some(run));
    pick(&mut app, 1, MenuItem::Duplicate);
    assert_eq!(sent(&mut rx), Some(WorkflowRequest::Duplicate(id("wf-2"))));
    assert_eq!(
        app.selected_workflow(),
        1,
        "a right click highlights its row"
    );
    pick(&mut app, 1, MenuItem::Enable);
    let enable = WorkflowRequest::SetEnabled {
        id: id("wf-2"),
        enabled: true,
    };
    assert_eq!(sent(&mut rx), Some(enable));
    assert_eq!(sent(&mut rx), None);

    pick(&mut app, 1, MenuItem::Open);
    assert_eq!(app.open_workflow_id(), Some("wf-2"));
}

#[test]
fn create_asks_for_a_name_in_new_workflow_and_rename_on_the_input_line() {
    let (mut app, mut rx) = workflows_app();
    click(&mut app, 2);
    assert_eq!(app.state(), AppState::Form);
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(sent(&mut rx), None, "a name is required");
    type_text(&mut app, "lint");
    app.handle_key(key(KeyCode::Enter));
    let create = WorkflowRequest::Create {
        name: "lint".to_string(),
    };
    assert_eq!(sent(&mut rx), Some(create));
    assert_eq!(app.chat_state, AppState::Idle);

    pick(&mut app, 0, MenuItem::Rename);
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
    pick(&mut app, 0, MenuItem::Delete);
    assert_eq!(app.workflow_prompt(), "Delete \"nightly\"? y/N ");
    assert_eq!(sent(&mut rx), None, "only asked so far");
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(app.chat_state, AppState::Idle);
    assert_eq!(sent(&mut rx), None, "Esc keeps it");

    pick(&mut app, 0, MenuItem::Delete);
    type_text(&mut app, "n");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(sent(&mut rx), None, "n keeps it");

    pick(&mut app, 0, MenuItem::Delete);
    type_text(&mut app, "y");
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(sent(&mut rx), Some(WorkflowRequest::Delete(id("wf-1"))));
    assert_eq!(app.open_workflow_id(), None, "it closes in the main area");
}

#[test]
fn a_click_opens_the_workflow_in_the_main_area() {
    let (mut app, mut rx) = workflows_app();
    assert_eq!(
        app.open_workflow_id(),
        Some("wf-1"),
        "the first, on arrival"
    );
    click(&mut app, 1);
    assert_eq!(app.open_workflow_id(), Some("wf-2"));
    assert!(app.workflow_draws_center());
    assert!(app.no_agent_on_screen());
    assert!(!app.app_empty());
    assert_eq!(
        app.app_chat_title(),
        Some((Some("deploy".to_string()), "webhook · 3 nodes".to_string()))
    );
    assert_eq!(sent(&mut rx), None);
    // Gone from the list, it closes, and the one left opens.
    list(&mut app, vec![summaries().remove(0)]);
    assert_eq!(app.open_workflow_id(), Some("wf-1"));
}

#[test]
fn a_click_on_new_workflow_asks_for_a_name() {
    let (mut app, _rx) = workflows_app();
    click(&mut app, 2);
    assert_eq!(app.selected_workflow(), 2, "+ New flow");
    assert_eq!(app.state(), AppState::Form, "in NEW FLOW");
    app.handle_key(key(KeyCode::Esc));
    assert!(
        !app.open_row_menu(Pane::Agents, NEW_ROW.x + 1, NEW_ROW.y),
        "it has no menu"
    );
}

#[test]
fn the_highlight_follows_its_workflow_when_the_list_changes() {
    let (mut app, _rx) = workflows_app();
    click(&mut app, 1);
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
    let (text, kind) = app.notifications.current().cloned().unwrap();
    assert_eq!(text, "A workflow that can't run can't be enabled");
    assert_eq!(kind, NotificationType::Error);
}

#[test]
fn a_new_workflow_is_highlighted_and_opened_once_listed() {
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
    assert_eq!(
        app.open_workflow_id(),
        Some("wf-3"),
        "open, as a click would"
    );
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

/// Workflow `id`'s canvas, as the core's answer to opening it puts up.
fn canvas(app: &mut App, id: &str) {
    app.open_workflow_graph(crate::WorkflowGraph {
        id: id.to_string(),
        name: id.to_string(),
        graph: crate::canvas::Graph::new(crate::canvas::Trigger::Schedule {
            cron: "0 9 * * *".to_string(),
        }),
        runs: Vec::new(),
    });
}

#[test]
fn the_first_workflow_opens_with_the_app_and_the_next_when_it_goes() {
    let (tx, mut rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    list(&mut app, summaries());
    assert_eq!(
        app.open_workflow_id(),
        None,
        "not while another app is in front"
    );
    app.show_agents_tab(AgentsTab::Workflows);
    assert_eq!(app.open_workflow_id(), Some("wf-1"), "the list is in");
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::WorkflowRequest(WorkflowRequest::List))
    ));
    assert!(matches!(
        rx.try_recv(),
        Ok(UiEvent::WorkflowRequest(WorkflowRequest::Open(open))) if open == id("wf-1")
    ));

    // Deleted elsewhere: its canvas closes and the next one opens.
    canvas(&mut app, "wf-1");
    list(&mut app, vec![summaries().remove(1)]);
    assert_eq!(app.open_workflow_id(), Some("wf-2"));
    assert_eq!(app.open_workflow_graph_id(), None, "wf-1's canvas is gone");

    // Nothing listed: nothing to open.
    list(&mut app, Vec::new());
    assert_eq!(app.open_workflow_id(), None);
}

#[test]
fn another_app_keeps_the_open_workflow_for_coming_back() {
    let (mut app, mut rx) = workflows_app();
    click(&mut app, 1);
    canvas(&mut app, "wf-2");
    assert!(app.workflow_on_screen());

    app.show_agents_tab(AgentsTab::Channels);
    assert!(!app.workflow_on_screen(), "out of sight");
    assert!(
        app.hosted_workflow().is_none(),
        "no canvas for the front end"
    );
    assert_eq!(app.open_workflow_id(), Some("wf-2"), "kept");
    let nodes = |app: &App| {
        app.open_workflow_state()
            .unwrap()
            .editor
            .graph()
            .nodes
            .len()
    };
    let before = nodes(&app);
    app.handle_key(key(KeyCode::Delete));
    app.handle_key(key(KeyCode::Char('+')));
    assert_eq!(nodes(&app), before, "its keys are CHANNELS' now");
    assert_eq!(app.input.text, "+", "typed in the input");

    while rx.try_recv().is_ok() {}
    app.show_agents_tab(AgentsTab::Workflows);
    assert!(app.workflow_on_screen(), "as it was left");
    assert_eq!(app.open_workflow_graph_id(), Some("wf-2"));
    assert_eq!(app.selected_workflow(), 1);
    let asked: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    assert!(
        matches!(
            &asked[..],
            [UiEvent::WorkflowRequest(WorkflowRequest::List)]
        ),
        "the list again, nothing opened afresh: {asked:?}"
    );
}

#[test]
fn an_agent_put_on_screen_brings_its_app_forward_and_the_workflow_waits() {
    use crate::events::AgentSummary;

    let mut app = App::new();
    let agent = |id: &str| AgentSummary {
        id: id.to_string(),
        name: id.to_string(),
        ..AgentSummary::default()
    };
    app.show_agents_tab(AgentsTab::Workflows);
    app.process_command(UiCommand::SetAgents(vec![agent("aa"), agent("bb")]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    assert_eq!(
        app.agents_tab(),
        AgentsTab::Workflows,
        "the session's first agent is no one the user went to"
    );
    list(&mut app, summaries());
    assert_eq!(app.open_workflow_id(), Some("wf-1"));

    // A run log's `open chat`, say.
    app.process_command(UiCommand::SetActiveAgent("bb".to_string()));
    assert_eq!(app.agents_tab(), AgentsTab::Projects);
    assert_eq!(app.active_agent_id(), "bb");
    app.show_agents_tab(AgentsTab::Workflows);
    assert_eq!(app.open_workflow_id(), Some("wf-1"), "as it was left");
}

#[test]
fn the_app_has_no_keys_or_hints_of_its_own() {
    let (mut app, mut rx) = workflows_app();
    canvas(&mut app, "wf-1");
    type_text(&mut app, "nrcxeg");
    assert_eq!(sent(&mut rx), None, "letters are only typed");
    assert_eq!(app.input.text, "nrcxeg");
    app.input.text.clear();
    app.input.cursor_pos = 0;
    app.handle_key(key(KeyCode::Esc));
    assert_eq!(
        app.open_workflow_graph_id(),
        Some("wf-1"),
        "Esc keeps it open"
    );
    assert_eq!(
        app.app_placeholder().as_deref(),
        Some("A flow has no chat; / runs a command")
    );
    assert_eq!(app.app_send_refusal(), "A flow has no chat");

    app.close_workflow_graph();
    assert_eq!(
        app.app_empty_message(),
        "Pick a flow on the left to open it."
    );
}
