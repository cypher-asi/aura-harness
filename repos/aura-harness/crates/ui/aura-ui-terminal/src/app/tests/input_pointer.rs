//! Selecting the input's text with the pointer: presses counted into
//! words and lines, Shift with a press, drags by the unit pressed, a
//! drag held past the box scrolling it, and what a selection made so
//! does with keys.

use super::*;

fn typed(text: &str) -> App {
    let mut app = App::new();
    type_chars(&mut app, text);
    app
}

/// Draw `app` on a 90 × 30 screen.
fn drawn(app: &mut App) -> ratatui::Terminal<ratatui::backend::TestBackend> {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(90, 30)).unwrap();
    draw(app, &mut terminal);
    terminal
}

fn press_at(app: &mut App, kind: MouseEventKind, (column, row): (u16, u16)) {
    app.handle_mouse(mouse(kind, column, row));
}

const DOWN: MouseEventKind = MouseEventKind::Down(MouseButton::Left);
const UP: MouseEventKind = MouseEventKind::Up(MouseButton::Left);
const DRAG: MouseEventKind = MouseEventKind::Drag(MouseButton::Left);

#[test]
fn a_double_click_selects_a_word_and_a_triple_click_the_line() {
    let mut app = typed("one two");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
    type_chars(&mut app, "three four");
    app.press_input_char(5, 2, false);
    assert_eq!(app.input_selection(), Some(4..7), "two");
    app.press_input_char(5, 3, false);
    assert_eq!(app.input_selection(), Some(0..7), "the first line");
    app.press_input_char(5, 4, false);
    assert_eq!(
        app.input_selection(),
        None,
        "a fourth press places the cursor"
    );
    assert_eq!(app.cursor_pos(), 5);

    let mut app = typed("one line only");
    app.press_input_char(2, 3, false);
    assert_eq!(
        app.input_selection(),
        Some(0..13),
        "a single line is the field"
    );
}

#[test]
fn shift_with_a_press_selects_from_the_cursor() {
    let mut app = typed("hello world");
    app.handle_key(key(KeyCode::Home));
    app.press_input_char(5, 1, true);
    assert_eq!(app.input_selection(), Some(0..5));
    app.release_input_drag();
    app.press_input_char(8, 1, true);
    assert_eq!(app.input_selection(), Some(0..8), "the other end stays");
}

#[test]
fn a_drag_after_a_double_click_grows_by_words() {
    let mut app = typed("alpha beta gamma delta");
    app.press_input_char(8, 2, false);
    assert_eq!(app.input_selection(), Some(6..10));
    app.drag_input_to(InputDragPoint::Char(13));
    assert_eq!(app.input_selection(), Some(6..16), "through gamma");
    app.drag_input_to(InputDragPoint::Char(2));
    assert_eq!(
        app.input_selection(),
        Some(0..10),
        "back over alpha, beta kept"
    );
    assert_eq!(app.cursor_pos(), 0, "the cursor at the end that moves");
    assert!(app.release_input_drag());
    app.drag_input_to(InputDragPoint::Char(20));
    assert_eq!(
        app.input_selection(),
        Some(0..10),
        "released, a drag does nothing"
    );
}

#[test]
fn typing_replaces_a_dragged_selection_and_backspace_removes_it() {
    let mut app = typed("hello world");
    app.press_input_char(0, 1, false);
    app.drag_input_to(InputDragPoint::Char(5));
    app.release_input_drag();
    type_chars(&mut app, "X");
    assert_eq!(app.input(), "X world");
    app.press_input_char(2, 1, false);
    app.drag_input_to(InputDragPoint::Char(7));
    app.handle_key(key(KeyCode::Backspace));
    assert_eq!((app.input(), app.cursor_pos()), ("X ", 2));
    assert!(!app.input_dragging(), "a key ends the drag");
}

#[test]
fn the_terminal_selects_on_the_cells_it_drew() {
    let mut app = typed("hello world");
    let terminal = drawn(&mut app);
    let (x, y) = cell_of(&terminal, "hello world").expect("drawn");
    for _ in 0..2 {
        press_at(&mut app, DOWN, (x + 7, y));
        press_at(&mut app, UP, (x + 7, y));
    }
    assert_eq!(
        app.input_selection(),
        Some(6..11),
        "a double click takes world"
    );

    app.input.clicks.reset();
    press_at(&mut app, DOWN, (x + 1, y));
    press_at(&mut app, DRAG, (x + 4, y));
    press_at(&mut app, UP, (x + 4, y));
    assert_eq!(app.input_selection(), Some(1..4), "a drag takes ell");
    assert!(!app.input_dragging());
    press_at(&mut app, DOWN, (x + 15, y));
    assert_eq!(
        (app.input_selection(), app.cursor_pos()),
        (None, 11),
        "past the text's end"
    );
}

/// Twenty lines `l00` to `l19`, the cursor at the end, drawn: the box
/// shows the last eight.
fn twenty_lines() -> (App, ratatui::Terminal<ratatui::backend::TestBackend>) {
    let mut app = App::new();
    for line in 0..20 {
        if line > 0 {
            app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
        }
        type_chars(&mut app, &format!("l{line:02}"));
    }
    let terminal = drawn(&mut app);
    (app, terminal)
}

#[test]
fn a_press_inside_the_box_leaves_the_text_where_it_is() {
    let (mut app, terminal) = twenty_lines();
    assert!(cell_of(&terminal, "l11").is_none(), "scrolled to the end");
    let at = cell_of(&terminal, "l13").expect("shown");
    press_at(&mut app, DOWN, at);
    press_at(&mut app, UP, at);
    assert_eq!(app.cursor_pos(), 13 * 4);
    let terminal = drawn(&mut app);
    assert_eq!(
        cell_of(&terminal, "l13"),
        Some(at),
        "the row stayed under the pointer"
    );
}

#[test]
fn a_drag_held_above_the_box_scrolls_it_a_row_a_step() {
    let (mut app, terminal) = twenty_lines();
    let (x, y) = cell_of(&terminal, "l15").expect("shown");
    let first = cell_of(&terminal, "l12").expect("the first row shown").1;
    press_at(&mut app, DOWN, (x, y));
    press_at(&mut app, DRAG, (x, first - 1));
    assert!(app.selection_scrolling(), "held past the top");
    app.tick();
    assert_eq!(app.input_selection(), Some(14 * 4..15 * 4), "a row up");
    for _ in 0..4 {
        app.step_input_drag();
    }
    assert_eq!(app.input_selection(), Some(10 * 4..15 * 4));
    let terminal = drawn(&mut app);
    assert_eq!(
        cell_of(&terminal, "l10").map(|at| at.1),
        Some(first),
        "scrolled to it"
    );
    press_at(&mut app, UP, (x, first - 1));
    assert!(!app.selection_scrolling(), "the release stops it");
    assert_eq!(
        app.input_selection(),
        Some(10 * 4..15 * 4),
        "the selection stays"
    );
}

#[test]
fn a_drag_held_below_runs_out_at_the_end() {
    let (mut app, _) = twenty_lines();
    app.press_input_char(17 * 4, 1, false);
    app.drag_input_to(InputDragPoint::Below);
    for _ in 0..5 {
        app.step_input_drag();
    }
    assert_eq!(app.input_selection(), Some(17 * 4..app.input().len()));
    assert!(!app.selection_scrolling(), "nothing more that way");
}

#[test]
fn a_press_the_front_end_passes_on_keeps_its_selection() {
    let mut app = typed("hello world");
    app.set_host_chat(true);
    drawn(&mut app);
    let area = app.areas.input.expect("the box drawn");
    app.press_input_char(8, 2, false);
    press_at(&mut app, DOWN, (area.x + area.width / 2, area.y));
    assert_eq!(app.input_selection(), Some(6..11));
}
