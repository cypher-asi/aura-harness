//! A selection in the lists docked under the chat, the to-do drawer and
//! the queued messages, follows their entries as they scroll: held past
//! their top or bottom it scrolls them, the wheel keeps it, and what
//! scrolled in is copied with it. Nothing is opened or moved.

use super::channel_member_chat::app_in_channel_with_events;
use super::*;
use crate::app::DockList;
use crate::events::{QueuedItemView, TodoState, TodoView};
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

fn todo(content: &str, state: TodoState) -> TodoView {
    TodoView {
        id: None,
        content: content.to_string(),
        state,
        assignee: None,
        task: None,
        proof: None,
        blocked_by: None,
        ready: false,
    }
}

/// Twenty open items, `Item 05` in progress and `Item 15` waiting on
/// the user, and one done: the drawer's picked view shows items 5 to 7,
/// then 15, then the history row, more than it has room for.
fn long_list() -> Vec<TodoView> {
    let mut todos: Vec<TodoView> = (0..20)
        .map(|i| todo(&format!("Item {i:02}"), TodoState::Pending))
        .collect();
    todos[5].state = TodoState::InProgress;
    todos[15].content = "Item 15 (needs you: sign in)".to_string();
    todos.push(todo("Shipped", TodoState::Completed));
    todos
}

fn drawer_app() -> (tempfile::TempDir, App) {
    let (dir, mut app, _rx) = app_in_channel_with_events("co");
    app.process_command(UiCommand::SetTodos(long_list()));
    (dir, app)
}

fn draw(app: &mut App) -> Buffer {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).expect("backend");
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::default()))
        .expect("draw");
    terminal.backend().buffer().clone()
}

/// The cell where `needle` starts in `buffer`, on its last row holding it.
fn find(buffer: &Buffer, needle: &str) -> (u16, u16) {
    (0..buffer.area.height)
        .rev()
        .find_map(|y| {
            let row: String = (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect();
            let at = row.find(needle)?;
            Some((u16::try_from(row[..at].chars().count()).ok()?, y))
        })
        .unwrap_or_else(|| panic!("{needle:?} is drawn"))
}

fn pointer(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(mouse(kind, column, row));
}

/// Where `list` drew its entries that scroll, and the list row on top.
fn view(app: &App, list: DockList) -> (Rect, usize) {
    let view = app.dock_view(list).expect("the entries scroll");
    (view.rows, view.top())
}

/// Hold a drag at `at` for `ticks` ticks of the held selection's
/// scrolling, drawing after each. Returns whether it scrolled at first.
fn hold(app: &mut App, at: (u16, u16), ticks: usize) -> bool {
    pointer(app, MouseEventKind::Drag(MouseButton::Left), at);
    let scrolling = app.selection_scrolling();
    for _ in 0..ticks {
        app.scroll_selection();
        draw(app);
    }
    scrolling
}

/// Let go at `at` and take what the release copied.
fn release(app: &mut App, at: (u16, u16)) -> String {
    pointer(app, MouseEventKind::Up(MouseButton::Left), at);
    assert!(!app.selection_scrolling(), "the release stops it");
    let buffer = draw(app);
    app.take_copy_text(&buffer)
        .expect("the selection is copied")
}

#[test]
fn a_selection_held_below_the_todo_drawer_scrolls_it_and_copies_what_came_in() {
    let (_dir, mut app) = drawer_app();
    let buffer = draw(&mut app);
    let start = find(&buffer, "Item 05");
    pointer(&mut app, MouseEventKind::Down(MouseButton::Left), start);
    draw(&mut app);
    let (rows, top) = view(&app, DockList::TodoDrawer);

    let below = (start.0, rows.bottom());
    assert!(hold(&mut app, below, 3), "held below the drawer's rows");
    let (_, scrolled) = view(&app, DockList::TodoDrawer);
    assert!(
        scrolled > top,
        "the drawer scrolled down: {top} to {scrolled}"
    );
    assert!(app.selection().is_some(), "the selection is kept");

    let copied = release(&mut app, below);
    assert!(copied.starts_with("Item 05"), "{copied:?}");
    for item in ["Item 00", "Item 04", "Item 06"] {
        assert!(copied.contains(item), "{item} in {copied:?}");
    }
    assert!(copied.contains("needs you"), "{copied:?}");
    assert!(!copied.contains("Finished"), "{copied:?}");
}

#[test]
fn a_selection_held_above_the_todo_drawers_picked_view_keeps_its_end_on_its_item() {
    let (_dir, mut app) = drawer_app();
    let buffer = draw(&mut app);
    let text = "Item 15 (needs you: sign in)";
    let start = find(&buffer, text);
    let end = (
        start.0 + u16::try_from(text.len()).expect("short") - 1,
        start.1,
    );
    pointer(&mut app, MouseEventKind::Down(MouseButton::Left), end);
    draw(&mut app);
    let (rows, _) = view(&app, DockList::TodoDrawer);

    let above = (start.0, rows.y - 1);
    assert!(hold(&mut app, above, 8), "held above the drawer's rows");
    let (_, top) = view(&app, DockList::TodoDrawer);
    assert_eq!(top, 0, "the drawer scrolled to its first item");

    let copied = release(&mut app, above);
    assert!(copied.contains("Item 05"), "{copied:?}");
    assert!(!copied.contains("Item 00"), "{copied:?}");
    assert!(
        copied.ends_with(text),
        "the selection still ends on it: {copied:?}"
    );
}

#[test]
fn the_wheel_over_the_todo_drawer_keeps_its_selection_on_its_text() {
    let (_dir, mut app) = drawer_app();
    let buffer = draw(&mut app);
    let start = find(&buffer, "Item 01");
    let end = (start.0 + 6, start.1);
    pointer(&mut app, MouseEventKind::Down(MouseButton::Left), start);
    pointer(&mut app, MouseEventKind::Drag(MouseButton::Left), end);
    pointer(&mut app, MouseEventKind::Up(MouseButton::Left), end);
    let buffer = draw(&mut app);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("Item 01"));

    pointer(&mut app, MouseEventKind::ScrollDown, start);
    let buffer = draw(&mut app);
    let moved = find(&buffer, "Item 01");
    assert_ne!(moved, start, "the drawer scrolled");
    assert!(app.selection().is_some(), "the wheel kept the selection");
    for x in moved.0..moved.0 + 7 {
        let cell = &buffer[(x, moved.1)];
        assert!(cell.modifier.contains(Modifier::REVERSED), "column {x}");
    }
}

/// Agent `aa` on screen with `count` messages queued, `m00` on.
fn queue_app(count: u64) -> (App, mpsc::Receiver<UiEvent>) {
    let (tx, rx) = mpsc::channel(16);
    let mut app = App::new().with_event_sender(tx);
    let agent = |id: &str| crate::events::AgentSummary {
        id: id.to_string(),
        name: id.to_uppercase(),
        ..Default::default()
    };
    app.process_command(UiCommand::SetAgents(vec![agent("aa")]));
    app.process_command(UiCommand::SetActiveAgent("aa".to_string()));
    let queue = (0..count)
        .map(|id| QueuedItemView {
            id,
            text: format!("m{id:02}"),
            editable: true,
            urgent: false,
        })
        .collect();
    app.process_command(UiCommand::SetQueue(queue));
    draw(&mut app);
    (app, rx)
}

fn order(app: &App) -> Vec<u64> {
    app.queue().iter().map(|item| item.id).collect()
}

#[test]
fn a_selection_held_past_the_queue_scrolls_it_both_ways_and_moves_nothing() {
    let (mut app, mut rx) = queue_app(12);
    let buffer = draw(&mut app);
    let start = find(&buffer, "m01");
    pointer(&mut app, MouseEventKind::Down(MouseButton::Left), start);
    draw(&mut app);
    let (rows, top) = view(&app, DockList::Queue);

    let below = (start.0, rows.bottom());
    assert!(hold(&mut app, below, 3), "held below the entries");
    let (_, down) = view(&app, DockList::Queue);
    assert!(down > top, "the queue scrolled down: {top} to {down}");
    let copied = release(&mut app, below);
    assert!(copied.starts_with("m01"), "{copied:?}");
    assert!(copied.contains("m07"), "{copied:?}");

    let buffer = draw(&mut app);
    let start = find(&buffer, "m06");
    let start = (start.0 + 2, start.1);
    pointer(&mut app, MouseEventKind::Down(MouseButton::Left), start);
    draw(&mut app);
    let above = (start.0, rows.y - 1);
    assert!(hold(&mut app, above, 4), "held above the entries");
    let (_, up) = view(&app, DockList::Queue);
    assert!(up < down, "the queue scrolled back up: {down} to {up}");
    let copied = release(&mut app, above);
    assert!(copied.contains("m03"), "{copied:?}");
    assert!(copied.ends_with("m06"), "{copied:?}");

    assert_eq!(order(&app), (0..12).collect::<Vec<u64>>(), "nothing moved");
    assert!(rx.try_recv().is_err(), "no queue action ran");
    assert!(app.detail_view().is_none(), "nothing opened");
}

#[test]
fn the_wheel_over_the_queue_keeps_its_selection() {
    let (mut app, _rx) = queue_app(12);
    let buffer = draw(&mut app);
    let start = find(&buffer, "m02");
    let end = (start.0 + 2, start.1);
    pointer(&mut app, MouseEventKind::Down(MouseButton::Left), start);
    pointer(&mut app, MouseEventKind::Drag(MouseButton::Left), end);
    pointer(&mut app, MouseEventKind::Up(MouseButton::Left), end);
    draw(&mut app);

    pointer(&mut app, MouseEventKind::ScrollDown, start);
    let buffer = draw(&mut app);
    let moved = find(&buffer, "m02");
    assert_eq!(moved.1 + 2, start.1, "the queue scrolled an entry");
    assert!(app.selection().is_some(), "the wheel kept the selection");
    let cell = &buffer[(moved.0, moved.1)];
    assert!(cell.modifier.contains(Modifier::REVERSED));
}
