//! Selecting a single-line field's text with the pointer, as the chat
//! input's: the list search row, a group being renamed and the channel
//! form's fields. Each test draws the screen, presses on the cells the
//! field's text was drawn on and checks the selection, the caret and
//! that the text stayed where it was.

use super::*;
use crate::app::{list_search::SearchList, FieldId};

const DOWN: MouseEventKind = MouseEventKind::Down(MouseButton::Left);
const UP: MouseEventKind = MouseEventKind::Up(MouseButton::Left);
const DRAG: MouseEventKind = MouseEventKind::Drag(MouseButton::Left);
const RIGHT: MouseEventKind = MouseEventKind::Down(MouseButton::Right);

/// The screen `app` draws, 100 × 30, a line per row.
fn screen_rows(app: &mut App) -> Vec<String> {
    drawn_text(app).lines().map(str::to_owned).collect()
}

/// The cell where `needle` starts on the screen `app` draws.
fn cell_where(app: &mut App, needle: &str) -> (u16, u16) {
    let rows = screen_rows(app);
    let row = rows.iter().position(|row| row.contains(needle));
    let row = row.unwrap_or_else(|| panic!("{needle:?} not drawn:\n{}", rows.join("\n")));
    let column = rows[row]
        .find(needle)
        .map_or(0, |at| rows[row][..at].chars().count());
    (u16::try_from(column).unwrap(), u16::try_from(row).unwrap())
}

fn at(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(mouse(kind, column, row));
}

fn shift_click(app: &mut App, (column, row): (u16, u16)) {
    app.handle_mouse(MouseEvent {
        kind: DOWN,
        column,
        row,
        modifiers: KeyModifiers::SHIFT,
    });
    at(app, UP, (column, row));
}

fn click(app: &mut App, spot: (u16, u16)) {
    at(app, DOWN, spot);
    at(app, UP, spot);
}

/// The CHANNELS search holding `query`, typed, then left so presses
/// start afresh, drawn.
fn searching(query: &str) -> (App, (u16, u16)) {
    let (mut app, _rx) = app_with_channel();
    app.set_list_search(SearchList::Channels, query);
    let spot = cell_where(&mut app, query);
    (app, spot)
}

fn search_text(app: &App) -> (String, Option<std::ops::Range<usize>>, usize) {
    let search = app.list_search(SearchList::Channels);
    let selected =
        crate::app::line_select::selected(&search.text, search.caret, search.selection.as_ref());
    (search.text.clone(), selected, search.caret)
}

#[test]
fn a_press_on_the_search_text_puts_the_caret_there_and_focuses_it() {
    let (mut app, (x, y)) = searching("hello world");
    click(&mut app, (x + 3, y));
    assert!(app.typing_in_search());
    assert_eq!(search_text(&app), ("hello world".into(), None, 3));
    assert_eq!(
        cell_where(&mut app, "hello world"),
        (x, y),
        "the text stayed"
    );
}

#[test]
fn a_drag_on_the_search_text_selects_and_typing_replaces_it() {
    let (mut app, (x, y)) = searching("hello world");
    at(&mut app, DOWN, (x, y));
    at(&mut app, DRAG, (x + 5, y));
    at(&mut app, UP, (x + 5, y));
    assert_eq!(search_text(&app).1, Some(0..5));
    type_chars(&mut app, "bye");
    assert_eq!(search_text(&app).0, "bye world");
}

#[test]
fn double_and_triple_clicks_take_a_word_and_the_whole_field() {
    let (mut app, (x, y)) = searching("hello world");
    click(&mut app, (x + 8, y));
    click(&mut app, (x + 8, y));
    assert_eq!(search_text(&app).1, Some(6..11), "world");
    click(&mut app, (x + 8, y));
    assert_eq!(search_text(&app).1, Some(0..11), "the field");
    app.handle_key(key(KeyCode::Backspace));
    assert_eq!(search_text(&app).0, "");
}

#[test]
fn shift_with_a_click_selects_from_the_caret() {
    let (mut app, (x, y)) = searching("hello world");
    click(&mut app, (x + 2, y));
    app.text_fields.clicks.reset();
    shift_click(&mut app, (x + 9, y));
    assert_eq!(search_text(&app).1, Some(2..9));
}

#[test]
fn a_drag_held_past_the_end_steps_a_character_a_tick() {
    let long = "abcdefghijklmnopqrstuvwxyz0123456789";
    let (mut app, _rx) = app_with_channel();
    app.set_list_search(SearchList::Channels, long);
    let (x, y) = cell_where(&mut app, "abcdefgh");
    let field = app.field_at(x, y).expect("the search text is recorded");
    let shown = usize::from(field.room);
    assert!(long.len() > shown, "the query is wider than the field");
    at(&mut app, DOWN, (x, y));
    at(&mut app, DRAG, (field.x + field.room + 2, y));
    assert!(app.selection_scrolling(), "held past the end");
    let before = search_text(&app).2;
    app.step_field_drag();
    assert_eq!(search_text(&app).2, before + 1, "a character on");
    at(&mut app, UP, (field.x + field.room + 2, y));
    assert!(!app.selection_scrolling());
}

#[test]
fn a_right_click_on_the_search_opens_its_text_menu() {
    use crate::app::context_menu::{MenuItem, MenuTarget, TextTarget};
    let (mut app, (x, y)) = searching("hello world");
    at(&mut app, RIGHT, (x + 1, y));
    let menu = app.context_menu().expect("the text menu");
    let field = FieldId::Search(SearchList::Channels);
    assert_eq!(menu.target, MenuTarget::Text(TextTarget::Field(field)));
    assert_eq!(menu.disabled, [MenuItem::Cut, MenuItem::Copy]);
    app.pick_menu_item(MenuItem::SelectAll);
    assert_eq!(search_text(&app).1, Some(0..11));
    at(&mut app, RIGHT, (x + 1, y));
    app.pick_menu_item(MenuItem::Cut);
    assert_eq!(search_text(&app).0, "");
    let copied = app.take_copy_text(&ratatui::buffer::Buffer::empty(Rect::new(0, 0, 4, 1)));
    assert_eq!(copied.as_deref(), Some("hello world"));
}

#[test]
fn the_renamed_heading_selects_with_the_pointer() {
    let (mut app, _rx) = app_with_channel();
    // A new group from the list's menu is named in place.
    let (x, y) = cell_where(&mut app, "#  zode");
    at(&mut app, RIGHT, (x, y + 2));
    app.handle_key(key(KeyCode::Enter));
    assert!(app.group_rename().is_some(), "renaming");
    app.handle_key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL));
    type_chars(&mut app, "Personal stuff");
    let (x, y) = cell_where(&mut app, "Personal stuff");
    click(&mut app, (x + 10, y));
    click(&mut app, (x + 10, y));
    let rename = app.group_rename().expect("still renaming");
    let selected = crate::app::line_select::selected(
        &rename.edit.text,
        rename.edit.caret,
        rename.selection.as_ref(),
    );
    assert_eq!(selected, Some(9..14), "a double click takes stuff");
    type_chars(&mut app, "things");
    assert_eq!(app.group_rename().unwrap().edit.text, "Personal things");
}

#[test]
fn a_channel_form_field_selects_and_its_menu_works_over_the_form() {
    use crate::app::context_menu::MenuItem;
    let (mut app, _rx) = app_with_channel();
    app.set_new_channel_area(Rect::new(1, 20, 18, 1));
    app.click_channel_row(5, 20);
    type_chars(&mut app, "my-slug");
    app.handle_key(key(KeyCode::Tab));
    type_chars(&mut app, "Hello there");
    let (x, y) = cell_where(&mut app, "my-slug");
    // Drag over `slug` in the slug field, which takes the keys.
    at(&mut app, DOWN, (x + 3, y));
    at(&mut app, DRAG, (x + 7, y));
    at(&mut app, UP, (x + 7, y));
    let slug = crate::app::channel_form::ChannelField::Slug;
    let focus = super::channel_form::form_focus(&app);
    assert_eq!(focus, Some(slug), "the press focused the slug");
    let form = app.channel_form().expect("the form stays open");
    assert_eq!(form.selection(slug), Some(3..7));
    at(&mut app, RIGHT, (x + 4, y));
    assert!(app.context_menu().is_some(), "the text menu over the form");
    assert!(app.menu_over_form());
    app.handle_key(key(KeyCode::Down));
    app.pick_menu_item(MenuItem::Cut);
    assert_eq!(app.channel_form().unwrap().text(slug), "my-");
    assert!(app.channel_form().is_some(), "the form is still open");
}
