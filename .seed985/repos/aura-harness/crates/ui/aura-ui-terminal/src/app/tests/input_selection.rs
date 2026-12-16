//! Selecting the input's text with Ctrl+A, and what then acts on the
//! selection: typing, Ctrl+C, Ctrl+X, a paste, and a masked prompt.

use super::*;
use ratatui::buffer::Buffer;

const CTRL: KeyModifiers = KeyModifiers::CONTROL;

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

fn ctrl(app: &mut App, c: char) {
    app.handle_key(KeyEvent::new(KeyCode::Char(c), CTRL));
}

/// What a copy put on the clipboard after the next frame.
fn copied(app: &mut App) -> Option<String> {
    app.take_copy_text(&Buffer::empty(Rect::new(0, 0, 10, 2)))
}

#[test]
fn ctrl_a_selects_the_whole_input_and_ctrl_c_copies_it() {
    let mut app = App::new();
    typed(&mut app, "hello wörld");
    app.handle_key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE));
    ctrl(&mut app, 'a');
    assert_eq!(app.input_selection(), Some(0.."hello wörld".len()));
    assert_eq!(app.cursor_pos(), app.input().len(), "the cursor at its end");
    assert!(app.request_copy(), "Ctrl+C has something to copy");
    assert_eq!(copied(&mut app).as_deref(), Some("hello wörld"));
    assert_eq!(app.input(), "hello wörld", "copying leaves the text");
}

#[test]
fn super_a_selects_all_too() {
    let mut app = App::new();
    typed(&mut app, "abc");
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::SUPER));
    assert_eq!(app.input(), "abc", "no `a` typed");
    assert_eq!(app.input_selection(), Some(0..3));
}

#[test]
fn typing_replaces_the_selection_and_ends_it() {
    let mut app = App::new();
    typed(&mut app, "old text");
    ctrl(&mut app, 'a');
    typed(&mut app, "new");
    assert_eq!(app.input(), "new");
    assert_eq!(app.input_selection(), None);
    assert!(!app.request_copy(), "nothing selected to copy");
}

#[test]
fn backspace_deletes_the_selection() {
    let mut app = App::new();
    typed(&mut app, "draft");
    ctrl(&mut app, 'a');
    app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!((app.input(), app.cursor_pos()), ("", 0));
}

#[test]
fn ctrl_x_cuts_the_selection_and_else_fills_the_screen_with_the_chat() {
    let mut app = App::new();
    typed(&mut app, "cut me");
    ctrl(&mut app, 'a');
    ctrl(&mut app, 'x');
    assert_eq!(app.input(), "", "cut out");
    assert_eq!(copied(&mut app).as_deref(), Some("cut me"));
    assert!(!app.chat_expanded(), "a cut is not the full-screen chat");
    ctrl(&mut app, 'x');
    assert!(app.chat_expanded(), "with nothing selected it still is");
}

#[test]
fn a_paste_replaces_the_selection() {
    let mut app = App::new();
    typed(&mut app, "replace this");
    ctrl(&mut app, 'a');
    app.handle_paste("pasted");
    assert_eq!(app.input(), "pasted");
    assert_eq!(app.cursor_pos(), "pasted".len());
}

#[test]
fn a_masked_prompt_is_selected_but_never_copied() {
    let mut app = App::new();
    app.chat_state = AppState::LoginPassword;
    typed(&mut app, "hunter2");
    ctrl(&mut app, 'a');
    assert_eq!(app.input_selection(), Some(0..7));
    assert!(!app.request_copy(), "a password stays off the clipboard");
    assert!(copied(&mut app).is_none());
    ctrl(&mut app, 'x');
    assert_eq!(app.input(), "hunter2", "nor is it cut");
    typed(&mut app, "x");
    assert_eq!(app.input(), "x", "but typing replaces it");
}

#[test]
fn the_last_selection_made_is_the_one_copied() {
    use ratatui::style::Style;
    let (mut app, _rx) = app_with_agent_areas();
    app.set_chat_text_area(Rect::new(23, 4, 54, 8));
    let mut buffer = Buffer::empty(Rect::new(0, 0, 80, 14));
    buffer.set_string(23, 4, "chat words", Style::default());
    typed(&mut app, "typed");
    ctrl(&mut app, 'a');

    app.handle_mouse(mouse(MouseEventKind::Down(MouseButton::Left), 23, 4));
    app.handle_mouse(mouse(MouseEventKind::Drag(MouseButton::Left), 32, 4));
    assert_eq!(app.input_selection(), None, "a selection on screen ends it");
    app.handle_mouse(mouse(MouseEventKind::Up(MouseButton::Left), 32, 4));
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("chat words"));
}
