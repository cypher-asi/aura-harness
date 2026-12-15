//! Selecting a queued entry's text: a drag copies it and neither opens
//! nor moves anything, within the entry or onto another; a drag from the
//! entry's handle, its icon column, moves it and selects nothing.

use super::*;
use ratatui::buffer::Buffer;

/// Draw a frame and return it.
fn drawn(app: &mut App) -> Buffer {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(120, 30)).unwrap();
    terminal
        .draw(|frame| crate::renderer::render(frame, app, &Theme::cyber()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The column where `needle` starts on screen row `y` of `buffer`.
fn column_of(buffer: &Buffer, y: u16, needle: &str) -> u16 {
    let row: String = (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect();
    let at = row
        .find(needle)
        .unwrap_or_else(|| panic!("{needle:?} on row {y}: {row:?}"));
    u16::try_from(row[..at].chars().count()).unwrap()
}

fn drag(app: &mut App, from: (u16, u16), to: (u16, u16)) {
    mouse(app, MouseEventKind::Down(MouseButton::Left), from);
    mouse(app, MouseEventKind::Drag(MouseButton::Left), to);
    mouse(app, MouseEventKind::Up(MouseButton::Left), to);
}

#[test]
fn a_drag_along_an_entrys_headline_copies_it_and_opens_nothing() {
    let (mut app, mut rx) = app_with_queue(three());
    let buffer = drawn(&mut app);
    let row = row_area(&app, 2).row;
    let x = column_of(&buffer, row.y, "second");
    drag(&mut app, (x, row.y), (x + 5, row.y));

    assert!(app.detail_view().is_none(), "the entry is not opened");
    assert!(events(&mut rx).is_empty(), "no queue action ran");
    assert_eq!(texts(&app), ["first", "second", "/compact"]);
    let buffer = drawn(&mut app);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("second"));
}

#[test]
fn a_drag_from_the_headline_to_the_detail_row_copies_both() {
    let (mut app, mut rx) = app_with_queue(three());
    let buffer = drawn(&mut app);
    let row = row_area(&app, 2).row;
    assert_eq!(row.height, 2, "an entry takes two rows");
    let x = column_of(&buffer, row.y, "second");
    let detail = row.y + 1;
    let end = column_of(&buffer, detail, "your message") + 11;
    drag(&mut app, (x, row.y), (end, detail));

    assert!(app.queue_drag().is_none(), "the entry did not move");
    assert_eq!(texts(&app), ["first", "second", "/compact"]);
    assert!(events(&mut rx).is_empty());
    assert!(app.detail_view().is_none());
    let buffer = drawn(&mut app);
    let copied = app.take_copy_text(&buffer).expect("copied");
    let lines: Vec<&str> = copied.lines().collect();
    assert_eq!(lines.len(), 2, "{copied:?}");
    assert!(lines[0].starts_with("second"), "{copied:?}");
    assert_eq!(lines[1].trim(), "your message", "{copied:?}");
}

#[test]
fn a_drag_from_one_entrys_text_onto_another_copies_both_and_moves_nothing() {
    let (mut app, mut rx) = app_with_queue(three());
    let buffer = drawn(&mut app);
    let from = row_area(&app, 2).row;
    let onto = row_area(&app, 1).row;
    let x = column_of(&buffer, from.y, "second");
    drag(&mut app, (x + 5, from.y), (x, onto.y));

    assert_eq!(texts(&app), ["first", "second", "/compact"]);
    assert!(events(&mut rx).is_empty(), "no queue action ran");
    assert!(app.queue_drag().is_none(), "nothing was dragged");
    assert!(app.detail_view().is_none(), "the entry is not opened");
    let buffer = drawn(&mut app);
    let copied = app.take_copy_text(&buffer).expect("copied");
    let lines: Vec<&str> = copied.lines().map(str::trim).collect();
    assert_eq!(lines, ["first", "your message", "●  second"], "{copied:?}");
}

#[test]
fn a_drag_from_an_entrys_handle_onto_another_moves_it_and_copies_nothing() {
    let (mut app, mut rx) = app_with_queue(three());
    let buffer = drawn(&mut app);
    let from = row_area(&app, 2).row;
    let onto = row_area(&app, 1).row;
    drag(&mut app, (from.x + 1, from.y + 1), (from.x + 4, onto.y));

    assert_eq!(texts(&app), ["second", "first", "/compact"]);
    assert!(matches!(
        events(&mut rx).as_slice(),
        [UiEvent::MoveQueued { id: 2, to: 0, .. }]
    ));
    assert!(app.selection().is_none(), "the handle selects nothing");
    assert!(app.take_copy_text(&buffer).is_none());
}
