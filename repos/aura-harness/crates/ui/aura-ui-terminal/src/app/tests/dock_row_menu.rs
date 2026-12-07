//! A right click on a row docked under the chat, a to-do of the drawer or
//! a queued message, opens its menu: Edit and Delete, read without "…".

use super::*;
use crate::app::context_menu::MenuItem;
use crate::events::{QueuedItemView, TodoChange, TodoEdit, TodoState, TodoView};

fn todo(id: &str, content: &str) -> TodoView {
    TodoView {
        id: Some(id.to_string()),
        content: content.to_string(),
        state: TodoState::Pending,
        assignee: None,
        task: None,
        proof: None,
        ready: false,
    }
}

fn queued(id: u64, text: &str, editable: bool) -> QueuedItemView {
    QueuedItemView {
        id,
        text: text.to_string(),
        editable,
        urgent: false,
    }
}

/// An app showing agent `aa`, with `todos` on its list and `queue`
/// waiting, drawn once.
fn docked_app(todos: Vec<TodoView>, queue: Vec<QueuedItemView>) -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    // On a held clock: the golden of the first screen with a menu open
    // shows the FILES tab still blank, however long the machine takes.
    app.hold_frame_time();
    app.process_command(UiCommand::SetAgents(vec![crate::events::AgentSummary {
        id: "aa".to_string(),
        name: "AA".to_string(),
        ..Default::default()
    }]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    app.process_command(UiCommand::SetTodos(todos));
    app.process_command(UiCommand::SetQueue(queue));
    drawn_text(&mut app);
    (app, rx)
}

/// The cell where `needle` starts on screen, on the lowest row holding it.
fn cell_of(app: &mut App, needle: &str) -> (u16, u16) {
    let drawn = drawn_text(app);
    let (row, line) = (drawn.lines().enumerate())
        .filter(|(_, line)| line.contains(needle))
        .last()
        .unwrap_or_else(|| panic!("no {needle:?}:\n{drawn}"));
    let column = line[..line.find(needle).unwrap()].chars().count();
    (u16::try_from(column).unwrap(), u16::try_from(row).unwrap())
}

fn right_click(app: &mut App, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind: MouseEventKind::Down(MouseButton::Right),
        column,
        row,
        modifiers: KeyModifiers::NONE,
    });
}

fn events(rx: &mut mpsc::Receiver<UiEvent>) -> Vec<UiEvent> {
    std::iter::from_fn(|| rx.try_recv().ok()).collect()
}

#[test]
fn a_todo_offers_edit_and_delete_without_dots() {
    let (mut app, _rx) = docked_app(vec![todo("1", "Review the parser")], Vec::new());
    let at = cell_of(&mut app, "Review the parser");
    right_click(&mut app, at);
    assert_eq!(menu_items(&app), [MenuItem::Edit, MenuItem::Delete]);
    let drawn = drawn_text(&mut app);
    assert!(
        drawn.contains(" Edit ") && drawn.contains(" Delete "),
        "{drawn}"
    );
    assert!(!drawn.contains("Edit…") && !drawn.contains("Delete…"));
}

#[test]
fn copy_comes_first_while_text_is_selected() {
    let (mut app, _rx) = docked_app(vec![todo("1", "Review the parser")], Vec::new());
    let (column, row) = cell_of(&mut app, "Review the parser");
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Drag(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        let column = if kind == MouseEventKind::Down(MouseButton::Left) {
            column
        } else {
            column + 5
        };
        app.handle_mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        });
    }
    drawn_text(&mut app);
    right_click(&mut app, (column, row));
    assert_eq!(
        menu_items(&app),
        [MenuItem::Copy, MenuItem::Edit, MenuItem::Delete]
    );
}

#[test]
fn delete_takes_the_todo_off_and_tells_the_session() {
    let todos = vec![todo("1", "Review the parser"), todo("2", "Tidy the docs")];
    let (mut app, mut rx) = docked_app(todos, Vec::new());
    let at = cell_of(&mut app, "Review the parser");
    right_click(&mut app, at);
    app.pick_menu_item(MenuItem::Delete);
    let asked = app.notification().map(|(text, _)| text.clone());
    assert_eq!(
        asked.as_deref(),
        Some("Delete to-do \"Review the parser\"? Press y to confirm")
    );
    assert!(events(&mut rx).is_empty(), "nothing before y");
    app.handle_key(KeyEvent::from(KeyCode::Char('y')));
    let sent = events(&mut rx);
    assert!(
        matches!(
            sent.as_slice(),
            [UiEvent::EditTodo(TodoEdit { agent_id, todo_id, change: TodoChange::Delete })]
                if agent_id == "aa" && todo_id == "1"
        ),
        "{sent:?}"
    );
    assert!(!drawn_text(&mut app).contains("Review the parser"));
    assert!(drawn_text(&mut app).contains("Tidy the docs"));
}

fn confirm_delete(app: &mut App, label: &str) {
    let at = cell_of(app, label);
    right_click(app, at);
    app.pick_menu_item(MenuItem::Delete);
    app.handle_key(KeyEvent::from(KeyCode::Char('y')));
}

#[test]
fn stale_lists_hide_only_the_deleted_id_until_a_post_steer_list_omits_it() {
    let (mut app, _rx) = docked_app(vec![todo("1", "Parse")], Vec::new());
    confirm_delete(&mut app, "Parse");
    let sibling = todo("2", "Updated sibling");
    let stale = vec![todo("1", "Renamed target"), sibling.clone()];
    // Absence before the turn accepted the delete isn't confirmation.
    app.process_command(UiCommand::SetTodos(Vec::new()));
    app.process_command(UiCommand::SetTodos(stale.clone()));
    assert_eq!(app.hud.todos.as_slice(), std::slice::from_ref(&sibling));
    app.process_command(UiCommand::TodoDeleteSteered("1".into()));
    app.process_command(UiCommand::SetTodos(stale));
    assert_eq!(app.hud.todos.as_slice(), std::slice::from_ref(&sibling));
    app.process_command(UiCommand::SetTodos(vec![sibling.clone()]));
    let recreated = vec![sibling, todo("1", "New task")];
    app.process_command(UiCommand::SetTodos(recreated.clone()));
    assert_eq!(app.hud.todos, recreated);
}

#[test]
fn refused_delete_restores_the_latest_target_and_keeps_sibling_updates() {
    let (mut app, _rx) = docked_app(vec![todo("1", "Parse"), todo("2", "Test")], Vec::new());
    confirm_delete(&mut app, "Parse");
    let latest = vec![todo("2", "Retest"), todo("1", "Reparse")];
    app.process_command(UiCommand::SetTodos(latest.clone()));
    assert_eq!(app.hud.todos, latest[..1]);
    app.process_command(UiCommand::TodoDeleteFinished("1".into()));
    assert_eq!(app.hud.todos, latest);
}

#[test]
fn failed_dispatch_warns_and_leaves_the_confirmed_row_visible() {
    let (mut app, rx) = docked_app(vec![todo("1", "Parse")], Vec::new());
    drop(rx);
    confirm_delete(&mut app, "Parse");
    assert_eq!(app.hud.todos, [todo("1", "Parse")]);
    assert_eq!(
        app.notification().map(|(text, _)| text.as_str()),
        Some("Could not send the to-do deletion")
    );
    app.process_command(UiCommand::SetTodos(vec![todo("1", "Reparse")]));
    assert_eq!(app.hud.todos, [todo("1", "Reparse")]);
}

#[test]
fn edit_opens_the_form_on_its_text_and_save_sends_the_new_one() {
    let waiting = TodoView::needs_you_content("Ship it", "approve the spend");
    let (mut app, mut rx) = docked_app(vec![todo("7", &waiting)], Vec::new());
    let at = cell_of(&mut app, "Ship it");
    right_click(&mut app, at);
    app.pick_menu_item(MenuItem::Edit);
    let drawn = drawn_text(&mut app);
    assert!(
        drawn.contains("EDIT TO-DO") && drawn.contains("Save"),
        "{drawn}"
    );
    let open = app.open_form().expect("the form is open");
    assert_eq!(
        open.kind.form().text(0).map(|t| t.text.as_str()),
        Some("Ship it")
    );

    type_keys(&mut app, " now");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::CONTROL));
    let sent = events(&mut rx);
    assert!(
        matches!(
            sent.as_slice(),
            [UiEvent::EditTodo(TodoEdit { todo_id, change: TodoChange::Content(text), .. })]
                if todo_id == "7" && text == "Ship it now"
        ),
        "{sent:?}"
    );
    assert!(app.open_form().is_none());
    assert!(drawn_text(&mut app).contains("Ship it now"));
}

#[test]
fn a_queued_message_offers_edit_and_delete_and_runs_them() {
    let queue = vec![queued(1, "first", true), queued(2, "/compact", false)];
    let (mut app, mut rx) = docked_app(Vec::new(), queue);
    let at = cell_of(&mut app, "first");
    right_click(&mut app, at);
    assert_eq!(menu_items(&app), [MenuItem::Edit, MenuItem::Delete]);
    app.pick_menu_item(MenuItem::Edit);
    assert_eq!(
        app.input.text, "first",
        "the message is in the input to edit"
    );

    let at = cell_of(&mut app, "/compact");
    right_click(&mut app, at);
    assert_eq!(
        menu_items(&app),
        [MenuItem::Delete],
        "work that isn't typed"
    );
    app.pick_menu_item(MenuItem::Delete);
    app.handle_key(KeyEvent::from(KeyCode::Char('y')));
    let sent = events(&mut rx);
    assert!(
        sent.iter()
            .any(|event| matches!(event, UiEvent::RemoveQueued { id: 2, .. })),
        "{sent:?}"
    );
}

#[test]
fn any_key_but_y_keeps_what_delete_was_asked_for() {
    let queue = vec![queued(1, "first", true)];
    let (mut app, mut rx) = docked_app(vec![todo("1", "Review the parser")], queue);
    for needle in ["Review the parser", "first"] {
        let at = cell_of(&mut app, needle);
        right_click(&mut app, at);
        app.pick_menu_item(MenuItem::Delete);
        app.handle_key(KeyEvent::from(KeyCode::Char('n')));
        assert!(drawn_text(&mut app).contains(needle), "{needle} stays");
    }
    assert!(events(&mut rx).is_empty());
}
