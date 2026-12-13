//! Text in the rows docked under the chat, the to-do drawer and the
//! status line under the input, is selected by a drag and copied when the
//! button comes up, as the chat's is. A drag never fires an item's click;
//! a plain click still does, on the release.

use super::channel_member_chat::{app_in_channel_with_events, switch_request};
use super::*;
use crate::app::ListPitch;
use crate::events::{TodoState, TodoView};
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

fn item(content: &str, assignee: Option<&str>) -> TodoView {
    TodoView {
        id: None,
        content: content.to_string(),
        state: TodoState::Pending,
        assignee: assignee.map(str::to_string),
        task: None,
        proof: None,
        blocked_by: None,
        ready: false,
    }
}

/// The channel `#zode` with the coordinator's list on screen, its first
/// item given to `RE36` (member `re`), and no events waiting.
fn drawer_app() -> (tempfile::TempDir, App, mpsc::Receiver<UiEvent>) {
    let (dir, mut app, mut rx) = app_in_channel_with_events("co");
    app.process_command(UiCommand::SetTodos(vec![
        item("Review the parser", Some("RE36")),
        item("Tidy the docs", None),
    ]));
    while rx.try_recv().is_ok() {}
    (dir, app, rx)
}

/// Draw a frame and return it.
fn draw(app: &mut App) -> Buffer {
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 30)).expect("backend");
    terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::default()))
        .expect("draw");
    terminal.backend().buffer().clone()
}

/// The cell where `needle` starts in `buffer`, on its last row holding
/// it (the docked rows are the lowest on screen).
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

/// Press at `from`, drag to `to` and let go there.
fn drag(app: &mut App, from: (u16, u16), to: (u16, u16)) {
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        from.0,
        from.1,
    ));
    app.handle_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), to.0, to.1));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), to.0, to.1));
}

/// The columns from `start` taken by `text`, its last one included.
fn across(start: (u16, u16), text: &str) -> (u16, u16) {
    let width = u16::try_from(text.chars().count()).expect("short");
    (start.0 + width - 1, start.1)
}

#[test]
fn a_drag_over_a_todo_item_copies_its_words_and_opens_nothing() {
    let (_dir, mut app, mut rx) = drawer_app();
    let buffer = draw(&mut app);
    let start = find(&buffer, "Review the parser");
    drag(&mut app, start, across(start, "Review the parser"));
    assert_eq!(switch_request(&mut rx), None, "the drag opened no agent");
    assert!(app.member_chat().is_none());
    let buffer = draw(&mut app);
    assert_eq!(
        app.take_copy_text(&buffer).as_deref(),
        Some("Review the parser")
    );
}

#[test]
fn a_todo_item_opens_on_the_release_of_a_plain_click() {
    let (_dir, mut app, mut rx) = drawer_app();
    let buffer = draw(&mut app);
    let (column, row) = find(&buffer, "Review the parser");
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), column, row));
    assert_eq!(
        switch_request(&mut rx),
        None,
        "the press alone opens nothing"
    );
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), column, row));
    assert_eq!(switch_request(&mut rx).as_deref(), Some("re"));
    assert_eq!(app.member_chat().map(|m| m.id.as_str()), Some("re"));
    assert!(app.selection().is_none(), "a click selects nothing");
    assert!(app.take_copy_text(&buffer).is_none(), "and copies nothing");
}

#[test]
fn the_drawers_selected_cells_take_the_text_selection_colors() {
    let (_dir, mut app, _rx) = drawer_app();
    let buffer = draw(&mut app);
    let start = find(&buffer, "Review the parser");
    let end = across(start, "Review");
    drag(&mut app, start, end);
    let buffer = draw(&mut app);
    let (fill, ink) = crate::Theme::default().colors.text_selection();
    for x in start.0..=end.0 {
        let cell = &buffer[(x, start.1)];
        assert!(cell.modifier.contains(Modifier::REVERSED), "column {x}");
        assert_eq!((cell.fg, cell.bg), (fill, ink), "column {x}");
    }
    let after = &buffer[(end.0 + 2, start.1)];
    assert!(
        !after.modifier.contains(Modifier::REVERSED),
        "past the drag"
    );
}

#[test]
fn at_a_taller_pitch_the_drawers_band_holds_the_selection() {
    let (_dir, mut app, _rx) = drawer_app();
    app.set_list_pitch(ListPitch { cell: 20, gap: 8 });
    let buffer = draw(&mut app);
    let start = find(&buffer, "Review the parser");
    let end = across(start, "Review");
    drag(&mut app, start, end);
    draw(&mut app);
    let band = app
        .list_bands()
        .iter()
        .find(|band| band.rows.contains(&start.1) && band.columns.contains(&start.0))
        .expect("the drawer is a band");
    for x in start.0..=end.0 {
        let cell = &band.row(start.1)[usize::from(x - band.columns.start)];
        assert!(cell.modifier.contains(Modifier::REVERSED), "column {x}");
        assert!(
            !band.is_covered(x, start.1),
            "column {x} is the drawer's own"
        );
    }
}

#[test]
fn a_drag_on_the_status_line_copies_it_and_a_click_does_nothing() {
    let (_dir, mut app, mut rx) = drawer_app();
    let buffer = draw(&mut app);
    let line = app.areas.status_line.expect("the status line is drawn");
    let row: String = (line.x..line.right())
        .map(|x| buffer[(x, line.y)].symbol())
        .collect();
    let at = row.find("Ready").expect("the status reads Ready");
    let start = (
        line.x + u16::try_from(row[..at].chars().count()).unwrap(),
        line.y,
    );

    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Left),
        start.0,
        start.1,
    ));
    app.handle_mouse(mouse(
        MouseEventKind::Up(MouseButton::Left),
        start.0,
        start.1,
    ));
    assert!(app.selection().is_none(), "a click selects nothing");
    assert!(app.take_copy_text(&buffer).is_none());
    assert_eq!(switch_request(&mut rx), None);

    drag(&mut app, start, across(start, "Ready"));
    let buffer = draw(&mut app);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("Ready"));
    let cell = &buffer[start];
    assert!(cell.modifier.contains(Modifier::REVERSED), "it is lit");
}

#[test]
fn a_right_click_on_the_drawer_offers_copy_of_its_selection() {
    let (_dir, mut app, _rx) = drawer_app();
    let buffer = draw(&mut app);
    let start = find(&buffer, "Review the parser");
    drag(&mut app, start, across(start, "Review"));
    let buffer = draw(&mut app);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("Review"));
    app.handle_mouse(mouse(
        MouseEventKind::Down(MouseButton::Right),
        start.0,
        start.1,
    ));
    assert!(
        menu_items(&app).contains(&super::super::context_menu::MenuItem::Copy),
        "{:?}",
        menu_items(&app)
    );
}
