//! A row of a channel's to-do drawer opens the member doing it the way a
//! click on that member's MEMBERS row does: its row is highlighted and its
//! chat shows, with nothing asked when it is on screen already. Only rows
//! whose agent can be opened light up; the drawer's own controls keep
//! their jobs.

use super::channel_member_chat::switch_request;
use super::*;
use crate::events::{AgentSummary, ChannelSummary, TodoState, TodoView};

/// MEMBERS index of `re37`, the second of the two `rust-engineer`s.
const RE37_ROW: usize = 2;

fn member(id: &str, code: &str, definition: &str) -> AgentSummary {
    AgentSummary {
        id: id.to_string(),
        code: Some(code.to_string()),
        name: format!("{definition} {code}"),
        definition: Some(definition.to_string()),
        ..AgentSummary::default()
    }
}

fn item(content: &str, assignee: Option<&str>) -> TodoView {
    TodoView {
        id: None,
        content: content.to_string(),
        state: TodoState::InProgress,
        assignee: assignee.map(str::to_string),
        task: None,
        blocked_by: None,
        ready: false,
        proof: None,
    }
}

/// `#zode` open, coordinated by `co`, with two `rust-engineer` members
/// (`RE36`, `RE37`) and the archived reviewer `AR9`; `active` on screen,
/// showing the to-dos `todos`, and `rx` watching what the app asks.
fn channel_with_todos(
    active: &str,
    todos: Vec<TodoView>,
) -> (tempfile::TempDir, App, mpsc::Receiver<UiEvent>) {
    let (dir, mut app, _rx) = app_with_workspace();
    app.process_command(UiCommand::SetChannels(vec![ChannelSummary {
        id: "c1".to_string(),
        slug: "zode".to_string(),
        coordinator_id: "co".to_string(),
        members: vec![
            member("co", "CO1", "coordinator"),
            member("re36", "RE36", "rust-engineer"),
            member("re37", "RE37", "rust-engineer"),
        ],
        archived_members: vec![AgentSummary {
            archived_at_ms: Some(1),
            ..member("ar", "AR9", "reviewer")
        }],
        ..ChannelSummary::default()
    }]));
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.open_channel_by_id("c1");
    app.process_command(UiCommand::SetActiveAgent("co".to_string()));
    app.process_command(UiCommand::SetActiveAgent(active.to_string()));
    app.process_command(UiCommand::SetTodos(todos));
    let (tx, rx) = mpsc::channel(64);
    app.link.event_tx = Some(tx);
    (dir, app, rx)
}

/// The screen cell of `needle`, `below` rows under where it is drawn.
fn cell_below(app: &mut App, needle: &str, below: u16) -> (u16, u16) {
    let screen = drawn_text(app);
    let (row, line) = screen
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(needle))
        .unwrap_or_else(|| panic!("no {needle:?} in\n{screen}"));
    let column = line.find(needle).map_or(0, |x| line[..x].chars().count());
    let row = u16::try_from(row).unwrap() + below;
    (u16::try_from(column).unwrap(), row)
}

fn hover(app: &mut App, (column, row): (u16, u16)) {
    app.handle_mouse(mouse(MouseEventKind::Moved, column, row));
}

#[test]
fn test_a_drawer_row_opens_its_member_from_either_line() {
    for below in [0, 1] {
        let todos = vec![item("Review the parser", Some("RE37"))];
        let (_dir, mut app, mut rx) = channel_with_todos("co", todos);
        let at = cell_below(&mut app, "Review the parser", below);
        hover(&mut app, at);
        assert_eq!(app.todo_hovered_item(), Some(0), "line {below} lights");
        click_at(&mut app, at);
        assert_eq!(
            switch_request(&mut rx).as_deref(),
            Some("re37"),
            "line {below}"
        );
        assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re37"));
        assert_eq!(app.selected_channel_member(), RE37_ROW);
        assert!(app.channel_open(), "the channel stays open");
    }
}

#[test]
fn test_a_drawer_row_of_the_member_on_screen_asks_nothing_as_its_members_row() {
    let todos = vec![item("Review the parser", Some("RE37"))];
    let (_dir, mut app, mut rx) = channel_with_todos("re37", todos);
    let at = cell_below(&mut app, "Review the parser", 0);
    click_at(&mut app, at);
    assert_eq!(switch_request(&mut rx), None, "it is on screen already");
    assert!(app.notifications.current().is_none(), "no toast");
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re37"));
    assert_eq!(app.selected_channel_member(), RE37_ROW);
}

#[test]
fn test_a_drawer_row_of_an_archived_member_opens_its_chat() {
    let todos = vec![item("Review the footer", Some("AR9"))];
    let (_dir, mut app, mut rx) = channel_with_todos("co", todos);
    let at = cell_below(&mut app, "Review the footer", 0);
    click_at(&mut app, at);
    assert_eq!(switch_request(&mut rx).as_deref(), Some("ar"));
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("ar"));
    let archived = app.channel_member_index("ar");
    assert_eq!(archived, Some(4), "past the members and ARCHIVED");
    assert_eq!(Some(app.selected_channel_member()), archived);
}

#[test]
fn test_a_drawer_row_with_no_single_agent_neither_lights_nor_opens() {
    let todos = vec![
        item("Tidy the docs", None),
        item("Fix the build", Some("rust-engineer")),
    ];
    let (_dir, mut app, mut rx) = channel_with_todos("co", todos);
    for needle in ["Tidy the docs", "Fix the build"] {
        let at = cell_below(&mut app, needle, 0);
        hover(&mut app, at);
        assert_eq!(app.todo_hovered_item(), None, "{needle} is not lit");
        click_at(&mut app, at);
        assert_eq!(switch_request(&mut rx), None, "{needle} opens nothing");
        assert_eq!(app.active_agent_id(), "co");
        assert!(app.member_chat().is_none());
    }
}

#[test]
fn test_the_drawers_controls_open_no_agent() {
    let mut todos = vec![item("Chore 0 ", Some("RE37"))];
    todos.extend((1..8).map(|i| TodoView {
        state: TodoState::Pending,
        ..item(&format!("Chore {i} "), None)
    }));
    let (_dir, mut app, mut rx) = channel_with_todos("co", todos);

    let more = cell_below(&mut app, " more", 0);
    click_at(&mut app, more);
    assert!(drawn_text(&mut app).contains("Chore 7 "), "+N more expands");
    // `less` takes the columns `+N more` had, on the header's new row.
    let less = cell_below(&mut app, "  less   ", 0);
    assert_eq!(less.0 + 3, more.0, "the slot starts where ` +3` did");
    click_at(&mut app, (less.0 + 2, less.1));
    assert!(!drawn_text(&mut app).contains("Chore 7 "), "less collapses");

    let header = cell_below(&mut app, "1 active", 0);
    click_at(&mut app, header);
    assert!(app.todo_drawer_folded(), "the header folds the drawer");

    assert_eq!(switch_request(&mut rx), None);
    assert_eq!(app.active_agent_id(), "co");
    assert!(app.member_chat().is_none());
}

/// The desktop asks for a frame only when a move changed how the screen
/// looks, so a move that lights another item, or none, must say so; one
/// that stays on the item lit must not.
#[test]
fn test_a_move_that_changes_the_lit_item_asks_for_a_redraw() {
    let todos = vec![
        item("Review the parser", Some("RE36")),
        item("Fix the build", Some("RE37")),
    ];
    let (_dir, mut app, _rx) = channel_with_todos("co", todos);
    let first = cell_below(&mut app, "Review the parser", 0);
    let second = cell_below(&mut app, "Fix the build", 0);
    let moved = |app: &mut App, (column, row): (u16, u16)| {
        app.handle_mouse(mouse(MouseEventKind::Moved, column, row))
    };

    assert!(moved(&mut app, first), "onto the first item");
    assert_eq!(app.todo_hovered_item(), Some(0));
    assert!(
        !moved(&mut app, (first.0 + 1, first.1)),
        "along the same item"
    );
    assert!(moved(&mut app, second), "on to the second item");
    assert_eq!(app.todo_hovered_item(), Some(1));
    assert!(moved(&mut app, (0, 0)), "off the drawer");
    assert_eq!(app.todo_hovered_item(), None);
}
