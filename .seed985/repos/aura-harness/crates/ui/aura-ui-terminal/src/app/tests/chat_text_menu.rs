//! The chat's text menu: a right click on the chat offers Copy, of what
//! is selected there, and nothing else.

use super::context_menu::{MenuItem, MenuTarget, TextTarget};
use super::*;
use ratatui::buffer::Buffer;
use ratatui::style::Style;

/// An app with "chat words" drawn on the chat's first row, and that row
/// to copy from.
fn chat_app() -> (App, Buffer) {
    let (mut app, _rx) = app_with_agent_areas();
    app.set_chat_text_area(Rect::new(23, 4, 54, 8));
    let mut buffer = Buffer::empty(Rect::new(0, 0, 80, 14));
    buffer.set_string(23, 4, "chat words", Style::default());
    (app, buffer)
}

/// Drag over "chat words", and take the copy the release made.
fn select_words(app: &mut App, buffer: &Buffer) {
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 23, 4));
    app.handle_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 32, 4));
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 32, 4));
    assert_eq!(app.take_copy_text(buffer).as_deref(), Some("chat words"));
}

fn right_click(app: &mut App, (column, row): (u16, u16)) {
    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Right), column, row));
}

#[test]
fn right_clicking_the_chat_offers_copy_of_its_selection() {
    let (mut app, buffer) = chat_app();
    select_words(&mut app, &buffer);
    right_click(&mut app, (40, 8));
    let menu = app.context_menu().expect("the chat's text menu");
    assert!(matches!(
        menu.target,
        MenuTarget::Text(TextTarget::Chat { copy: Some(_), .. })
    ));
    assert_eq!(menu.items, [MenuItem::Copy]);
    assert!(menu.disabled.is_empty());
    assert!(app.selection().is_some(), "the selection stays on screen");

    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.context_menu().is_none());
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("chat words"));
}

#[test]
fn picking_copy_copies_the_chats_selection() {
    let (mut app, buffer) = chat_app();
    select_words(&mut app, &buffer);
    right_click(&mut app, (40, 8));
    app.pick_menu_item(MenuItem::Copy);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("chat words"));
}

#[test]
fn with_nothing_selected_copy_is_shown_but_does_nothing() {
    let (mut app, buffer) = chat_app();
    right_click(&mut app, (40, 8));
    let menu = app.context_menu().expect("the chat's text menu");
    assert_eq!(menu.disabled, [MenuItem::Copy]);
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(app.context_menu().is_some(), "Copy does nothing");
    assert!(app.take_copy_text(&buffer).is_none());
}

#[test]
fn the_chat_a_front_end_draws_gets_the_same_menu() {
    let (mut app, buffer) = chat_app();
    app.open_chat_text_menu((40, 8), None, Some("drawn natively".to_string()));
    app.pick_menu_item(MenuItem::Copy);
    assert_eq!(
        app.take_copy_text(&buffer).as_deref(),
        Some("drawn natively")
    );
    app.open_chat_text_menu((40, 8), None, None);
    let menu = app.context_menu().expect("opened with nothing selected");
    assert_eq!(menu.disabled, [MenuItem::Copy]);
}
