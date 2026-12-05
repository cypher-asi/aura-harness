//! The canvas's right-click menus: what each holds and greys out, and
//! what each pick does to the graph, saved to the core.

use super::sync_tests::{opened, requests, workflow};
use super::tests::{draw, text};
use crate::app::context_menu::MenuItem;
use crate::app::{App, MenuTarget};
use crate::events::{UiCommand, UiEvent, WorkflowDetail, WorkflowRequest, WorkflowUpdate};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use tokio::sync::mpsc;

/// `wf-1` open with `definitions` named: its ignition `start` at (2, 2)
/// joined to `review` at (40, 2), drawn so the canvas knows its cells.
fn canvas(definitions: &[&str]) -> (App, mpsc::Receiver<UiEvent>) {
    let (mut app, mut rx) = opened();
    let detail = WorkflowDetail {
        workflow: workflow(4),
        problems: Vec::new(),
        definitions: definitions.iter().map(ToString::to_string).collect(),
    };
    app.process_command(UiCommand::WorkflowUpdate(WorkflowUpdate::SetWorkflow(
        Box::new(detail),
    )));
    draw(&mut app);
    requests(&mut rx);
    (app, rx)
}

/// A right press on canvas cell `(x, y)`.
fn right_click(app: &mut App, (x, y): (u16, u16)) {
    let area = app.open_workflow_state().unwrap().editor.view.area;
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Right),
        column: area.x + x,
        row: area.y + y,
        modifiers: KeyModifiers::NONE,
    });
}

fn key(app: &mut App, code: KeyCode) {
    assert!(app.handle_context_menu_key(KeyEvent::new(code, KeyModifiers::NONE)));
}

/// The open menu's target, items and greyed-out items.
fn menu(app: &App) -> (MenuTarget, Vec<MenuItem>, Vec<MenuItem>) {
    let menu = app.context_menu().expect("a menu is open");
    (
        menu.target.clone(),
        menu.items.clone(),
        menu.disabled.clone(),
    )
}

fn saves(rx: &mut mpsc::Receiver<UiEvent>) -> usize {
    requests(rx)
        .iter()
        .filter(|r| matches!(r, WorkflowRequest::SaveGraph { .. }))
        .count()
}

fn ids(app: &App) -> Vec<String> {
    let editor = &app.open_workflow_state().unwrap().editor;
    editor.graph().nodes.iter().map(|n| n.id.clone()).collect()
}

#[test]
fn the_empty_canvas_offers_its_agents_and_adds_one_where_clicked() {
    let (mut app, mut rx) = canvas(&["reviewer", "writer"]);
    right_click(&mut app, (20, 15));
    let (target, items, disabled) = menu(&app);
    assert_eq!(target, MenuTarget::Canvas { at: (20, 15) });
    assert_eq!(items, [MenuItem::AddNode]);
    assert!(disabled.is_empty());
    assert!(text(&draw(&mut app)).contains("Add agent"));

    // Into its submenu, down to `writer`, and pick it.
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Down);
    assert!(text(&draw(&mut app)).contains("writer"));
    key(&mut app, KeyCode::Enter);
    assert!(app.context_menu().is_none());
    let state = app.open_workflow_state().unwrap();
    let added = state
        .editor
        .selected_node()
        .expect("the new node is selected");
    assert_eq!((added.id.as_str(), added.at), ("writer", (20, 15)));
    assert_eq!(saves(&mut rx), 1);
}

#[test]
fn with_no_agents_add_is_greyed_out() {
    let (mut app, _rx) = canvas(&[]);
    right_click(&mut app, (20, 15));
    let (_, items, disabled) = menu(&app);
    assert_eq!(items, disabled, "nothing to add");
}

#[test]
fn a_node_offers_edit_duplicate_disconnect_and_delete() {
    let (mut app, mut rx) = canvas(&["reviewer"]);
    right_click(&mut app, (45, 3));
    let (target, items, disabled) = menu(&app);
    assert_eq!(target, MenuTarget::CanvasNode("review".to_string()));
    assert_eq!(
        items,
        [
            MenuItem::Edit,
            MenuItem::Duplicate,
            MenuItem::Disconnect,
            MenuItem::Delete
        ]
    );
    assert!(disabled.is_empty());
    let shown = text(&draw(&mut app));
    for label in ["Edit", "Duplicate", "Disconnect", "Delete"] {
        assert!(shown.contains(label), "{label}: {shown}");
    }
    assert!(!shown.contains("Delete…"), "nothing asks first");

    app.pick_menu_item(MenuItem::Duplicate);
    assert_eq!(ids(&app), ["start", "review", "reviewer"]);
    assert_eq!(saves(&mut rx), 1);

    right_click(&mut app, (45, 3));
    app.pick_menu_item(MenuItem::Disconnect);
    assert!(app
        .open_workflow_state()
        .unwrap()
        .editor
        .graph()
        .edges
        .is_empty());
    assert_eq!(saves(&mut rx), 1);

    right_click(&mut app, (45, 3));
    app.pick_menu_item(MenuItem::Delete);
    assert_eq!(ids(&app), ["start", "reviewer"]);
    assert_eq!(saves(&mut rx), 1);
}

#[test]
fn edit_shows_the_node_settings_and_the_ignition_keeps_its_place() {
    let (mut app, _rx) = canvas(&[]);
    right_click(&mut app, (5, 3));
    let (target, items, disabled) = menu(&app);
    assert_eq!(target, MenuTarget::CanvasNode("start".to_string()));
    assert_eq!(
        items,
        [MenuItem::Edit, MenuItem::Disconnect, MenuItem::Delete],
        "no copy of the one ignition"
    );
    assert_eq!(disabled, [MenuItem::Delete]);
    app.pick_menu_item(MenuItem::Edit);
    let state = app.open_workflow_state().unwrap();
    assert_eq!(state.panel, super::WorkflowPanel::Settings);
    assert_eq!(
        state.editor.selected_node().map(|n| n.id.as_str()),
        Some("start")
    );
}

#[test]
fn an_edge_offers_delete() {
    let (mut app, mut rx) = canvas(&[]);
    let route = app.open_workflow_state().unwrap().editor.index().route(0);
    let cell = route.unwrap().cells().nth(3).unwrap();
    right_click(&mut app, cell);
    let (target, items, _) = menu(&app);
    assert_eq!(
        target,
        MenuTarget::CanvasEdge {
            from: "start".to_string(),
            to: "review".to_string()
        }
    );
    assert_eq!(items, [MenuItem::Delete]);
    app.pick_menu_item(MenuItem::Delete);
    assert!(app
        .open_workflow_state()
        .unwrap()
        .editor
        .graph()
        .edges
        .is_empty());
    assert_eq!(saves(&mut rx), 1);
}

#[test]
fn an_open_menu_takes_the_press_the_canvas_would_have() {
    let (mut app, _rx) = canvas(&["reviewer"]);
    right_click(&mut app, (20, 15));
    let area = app.open_workflow_state().unwrap().editor.view.area;
    // A press on the node far from the menu closes it and does nothing else.
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Left),
        column: area.x + 5,
        row: area.y + 3,
        modifiers: KeyModifiers::NONE,
    });
    assert!(app.context_menu().is_none());
    assert!(app
        .open_workflow_state()
        .unwrap()
        .editor
        .gesture()
        .is_none());
}
