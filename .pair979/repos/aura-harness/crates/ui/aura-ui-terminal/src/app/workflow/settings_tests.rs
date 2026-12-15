//! NODE's settings edited from the panel: a click asks for the new value
//! on the input line, filled with the one it has, and Enter saves the
//! graph with it, keeping what the canvas doesn't show; the placement
//! flips on a click; a bad answer says why and saves nothing; and the
//! canvas menu's Edit opens NODE.

use super::sync_tests::{opened, requests};
use super::tests::draw;
use super::*;
use crate::app::context_menu::MenuItem;
use crate::app::MenuTarget;
use crate::canvas::Selected;
use crate::events::{WorkflowRequest, WorkflowUpdate};
use aura_core_workflows as core;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};

/// `wf-1` open with its reviewer selected and NODE shown, drawn.
fn on_reviewer() -> (App, tokio::sync::mpsc::Receiver<UiEvent>) {
    let (mut app, mut rx) = opened();
    let open = app.open_workflow_mut().unwrap();
    open.editor.select(Some(Selected::Node(1)));
    app.select_pane_tab(crate::PaneTab::Workflow(WorkflowTab::Node));
    draw(&mut app);
    requests(&mut rx);
    (app, rx)
}

/// Press the panel's link to `field`.
fn press(app: &mut App, field: NodeField) {
    draw(app);
    let links = &app.open_workflow_state().unwrap().links;
    let wanted = PanelLink::Setting(field);
    let at = links.iter().find(|(_, link)| *link == wanted);
    let at = at
        .unwrap_or_else(|| panic!("no {field:?} link in {links:?}"))
        .0;
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: at.x,
        row: at.y,
        modifiers: KeyModifiers::NONE,
    });
}

/// Answer the input line with `text`.
fn answer(app: &mut App, text: &str) {
    app.input.text = text.to_string();
    app.input.cursor_pos = text.len();
    app.handle_key(KeyEvent::from(KeyCode::Enter));
}

/// The reviewer as the one save sent stores it.
fn saved_reviewer(rx: &mut tokio::sync::mpsc::Receiver<UiEvent>) -> core::AgentNode {
    let saves: Vec<_> = requests(rx)
        .into_iter()
        .filter_map(|request| match request {
            WorkflowRequest::SaveGraph { graph, .. } => Some(graph),
            _ => None,
        })
        .collect();
    let [graph] = &saves[..] else {
        panic!("one save: {saves:?}");
    };
    let review = graph.nodes.iter().find(|n| n.id.as_str() == "review");
    match &review.unwrap().kind {
        core::NodeKind::Agent(agent) => agent.clone(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_prompt_is_asked_for_filled_in_and_saved_keeping_the_rest() {
    let (mut app, mut rx) = on_reviewer();
    press(&mut app, NodeField::Prompt);
    assert_eq!(app.workflow_prompt(), "Prompt of reviewer: ");
    assert_eq!(app.input.text, "Review the PR", "filled with what it has");
    answer(&mut app, "Review the PR twice");
    let agent = saved_reviewer(&mut rx);
    assert_eq!(agent.instructions.0, "Review the PR twice");
    assert_eq!(
        agent.retry.max_attempts, 3,
        "what the canvas doesn't show stays"
    );
    let node = app.open_workflow_state().unwrap().editor.selected_node();
    assert_eq!(
        NodeField::Prompt.value(node.unwrap()),
        "Review the PR twice"
    );
    assert_eq!(app.workflow_tab(), Some(WorkflowTab::Node));
}

#[test]
fn the_model_and_timeout_are_set_and_the_placement_flips() {
    let (mut app, mut rx) = on_reviewer();
    press(&mut app, NodeField::Model);
    answer(&mut app, "opus");
    assert_eq!(saved_reviewer(&mut rx).model.as_deref(), Some("opus"));
    press(&mut app, NodeField::Timeout);
    answer(&mut app, "5m");
    assert_eq!(saved_reviewer(&mut rx).timeout_ms, 300_000);
    press(&mut app, NodeField::Placement);
    assert_eq!(saved_reviewer(&mut rx).placement, core::Placement::Local);
}

#[test]
fn a_bad_answer_says_why_and_saves_nothing_and_esc_leaves_it() {
    let (mut app, mut rx) = on_reviewer();
    press(&mut app, NodeField::Timeout);
    answer(&mut app, "soon");
    assert!(requests(&mut rx).is_empty());
    let notice = app.open_workflow_state().unwrap().notice.clone();
    assert!(notice.is_some_and(|n| n.contains("seconds")));
    press(&mut app, NodeField::Agent);
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    assert!(requests(&mut rx).is_empty(), "Esc changes nothing");
    assert_eq!(app.workflow_prompt(), "");
}

#[test]
fn the_canvas_menus_edit_opens_node_whatever_the_panel_showed() {
    let (mut app, _rx) = on_reviewer();
    app.select_pane_tab(crate::PaneTab::Workflow(WorkflowTab::History));
    app.run_canvas_item(MenuItem::Edit, &MenuTarget::CanvasNode("review".into()));
    assert_eq!(app.workflow_tab(), Some(WorkflowTab::Node));
    let screen = super::tests::text(&draw(&mut app));
    assert!(screen.contains("Edit prompt"), "{screen}");
}

#[test]
fn a_refused_settings_save_is_said_on_the_canvas() {
    let (mut app, _rx) = on_reviewer();
    let refused = WorkflowUpdate::ActionFailed {
        id: None,
        message: "the schedule is not a cron".to_string(),
    };
    app.process_command(crate::events::UiCommand::WorkflowUpdate(refused));
    let notice = app.open_workflow_state().unwrap().notice.clone();
    assert_eq!(notice.as_deref(), Some("the schedule is not a cron"));
}
