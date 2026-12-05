//! The text menu: Cut, Copy, Paste and Select all on the input box, each
//! enabled only when it applies, and the keys and pointer passing over
//! the ones that do not.

use super::*;
use crossterm::event::KeyCode;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;

const INPUT_ITEMS: [MenuItem; 4] = [
    MenuItem::Cut,
    MenuItem::Copy,
    MenuItem::Paste,
    MenuItem::SelectAll,
];

/// An app whose input box is at columns 10 to 49 of rows 20 to 22,
/// holding `text`.
fn input_app(text: &str) -> App {
    let mut app = App::new();
    app.set_input_area(Rect::new(10, 20, 40, 3));
    for c in text.chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app
}

fn right_click_input(app: &mut App) -> &ContextMenu {
    press(app, MouseButton::Right, (12, 21));
    app.context_menu().expect("the text menu opened")
}

fn copied(app: &mut App) -> Option<String> {
    app.take_copy_text(&Buffer::empty(Rect::new(0, 0, 10, 2)))
}

#[test]
fn right_click_in_the_input_box_opens_the_text_menu() {
    let mut app = input_app("");
    let menu = right_click_input(&mut app);
    assert_eq!(menu.target, MenuTarget::Text(TextTarget::Input));
    assert_eq!(menu.items, INPUT_ITEMS);
    assert_eq!(
        menu.disabled,
        [MenuItem::Cut, MenuItem::Copy, MenuItem::SelectAll],
        "an empty input has nothing to cut, copy or select"
    );
    assert_eq!(
        menu.selected, 2,
        "it opens on Paste, the first that applies"
    );
    assert!(!app.take_paste_request(), "a right click no longer pastes");

    press(&mut app, MouseButton::Right, (12, 5));
    assert!(app.context_menu().is_none(), "outside the box it closes");
}

#[test]
fn cut_and_copy_need_a_selection_and_select_all_text_not_all_selected() {
    let mut app = input_app("hello world");
    let menu = right_click_input(&mut app);
    assert_eq!(menu.disabled, [MenuItem::Cut, MenuItem::Copy]);
    app.pick_menu_item(MenuItem::SelectAll);
    assert_eq!(app.input_selection(), Some(0..11));

    let menu = right_click_input(&mut app);
    assert_eq!(menu.disabled, [MenuItem::SelectAll]);
    app.pick_menu_item(MenuItem::Copy);
    assert_eq!(copied(&mut app).as_deref(), Some("hello world"));
    assert_eq!(app.input(), "hello world");

    right_click_input(&mut app);
    app.pick_menu_item(MenuItem::Cut);
    assert_eq!(copied(&mut app).as_deref(), Some("hello world"));
    assert_eq!(app.input(), "");

    right_click_input(&mut app);
    app.pick_menu_item(MenuItem::Paste);
    assert!(app.take_paste_request(), "Paste reads the clipboard");
}

#[test]
fn a_disabled_item_does_nothing_and_the_keys_pass_over_it() {
    let mut app = input_app("ab");
    right_click_input(&mut app);
    let selected = |app: &App| app.context_menu().map(|menu| menu.selected);
    app.handle_key(key(KeyCode::Down));
    assert_eq!(selected(&app), Some(3), "Select all");
    app.handle_key(key(KeyCode::Down));
    assert_eq!(selected(&app), Some(2), "wraps past Cut and Copy to Paste");
    app.handle_key(key(KeyCode::Up));
    assert_eq!(selected(&app), Some(3), "up past Copy and Cut, wrapping");

    if let Some(menu) = app.context_menu.as_mut() {
        menu.selected = 0;
    }
    app.handle_key(key(KeyCode::Enter));
    assert!(app.context_menu().is_some(), "Enter on Cut keeps the menu");
    assert_eq!(app.input(), "ab");
    assert!(copied(&mut app).is_none());
}

#[test]
fn a_click_on_a_disabled_item_keeps_the_menu_open() {
    let mut app = input_app("ab");
    screen(&mut app, 30);
    let input = app.areas.input.expect("the input box is drawn");
    press(&mut app, MouseButton::Right, (input.x + 2, input.y));
    let rows = screen(&mut app, 30);
    let cut = cell_of(&rows, " Cut ");
    press(&mut app, MouseButton::Left, (cut.0 + 1, cut.1));
    assert!(app.context_menu().is_some(), "Cut is disabled");
    let paste = cell_of(&rows, " Paste ");
    press(&mut app, MouseButton::Left, (paste.0 + 1, paste.1));
    assert!(app.context_menu().is_none());
    assert!(app.take_paste_request());
}

#[test]
fn the_menu_is_drawn_with_its_disabled_items_faint() {
    let mut app = input_app("");
    right_click_input(&mut app);
    let buffer = draw(&mut app, 30);
    let rows = screen(&mut app, 30);
    for label in ["Cut", "Copy", "Paste", "Select all"] {
        assert!(rows.iter().any(|row| row.contains(label)), "{label}");
    }
    let faint = crate::Theme::cyber().colors.faint;
    let (column, row) = cell_of(&rows, " Cut ");
    assert_eq!(buffer[(column + 1, row)].fg, faint, "Cut reads faint");
    let (column, row) = cell_of(&rows, " Paste ");
    assert_ne!(buffer[(column + 1, row)].fg, faint, "Paste does not");
}

#[test]
fn a_sign_in_prompt_has_the_text_menu_too() {
    let mut app = input_app("");
    app.chat_state = AppState::LoginEmail;
    for c in "me@example.com".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    right_click_input(&mut app);
    assert!(app.context_menu_allowed());
    let rows = screen(&mut app, 30);
    assert!(rows.iter().any(|row| row.contains("Select all")));
    app.handle_key(key(KeyCode::Down));
    app.handle_key(key(KeyCode::Enter));
    assert_eq!(
        app.input_selection(),
        Some(0..14),
        "Select all, by the keys"
    );
}

#[test]
fn the_selected_input_is_drawn_in_the_text_selection_colors() {
    let mut app = App::new();
    for c in "pick me".chars() {
        app.handle_key(key(KeyCode::Char(c)));
    }
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
    let buffer = draw(&mut app, 30);
    let rows = screen(&mut app, 30);
    let (column, row) = cell_of(&rows, "pick me");
    let (fill, ink) = crate::Theme::cyber().colors.text_selection();
    for x in column..column + 7 {
        let cell = &buffer[(x, row)];
        assert_eq!((cell.bg, cell.fg), (fill, ink), "{x}");
    }
    let after = &buffer[(column + 7, row)];
    assert_ne!(after.bg, fill, "only the text");
}

#[test]
fn paste_is_greyed_out_only_when_the_clipboard_is_known_empty() {
    use crate::clipboard::Peek;
    let cases: [(fn() -> Peek, bool); 3] = [
        (|| Peek::Empty, false),
        (|| Peek::Filled, true),
        (|| Peek::Unknown, true),
    ];
    for (peek, enabled) in cases {
        let mut app = input_app("ab");
        app.set_clipboard_peek(peek);
        let menu = right_click_input(&mut app);
        assert_eq!(
            !menu.is_disabled(MenuItem::Paste),
            enabled,
            "{:?}",
            peek()
        );
    }
}

#[test]
fn cut_and_copy_turn_on_once_the_pointer_selected() {
    let mut app = input_app("hello world");
    let menu = right_click_input(&mut app);
    assert_eq!(menu.disabled, [MenuItem::Cut, MenuItem::Copy]);
    app.context_menu = None;
    app.press_input_char(0, 1, false);
    app.drag_input_to(crate::app::InputDragPoint::Char(5));
    app.release_input_drag();
    let menu = right_click_input(&mut app);
    assert!(menu.disabled.is_empty(), "{:?}", menu.disabled);
    assert_eq!(app.input_selection(), Some(0..5), "the right click kept it");
    app.pick_menu_item(MenuItem::Cut);
    assert_eq!(copied(&mut app).as_deref(), Some("hello"));
    assert_eq!(app.input(), " world");
}
