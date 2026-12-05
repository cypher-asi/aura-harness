//! Editing the input line with the keys.

use super::*;

fn app_with(input: &str, cursor: usize) -> App {
    let mut app = App::new();
    app.input.text = input.to_string();
    app.input.cursor_pos = cursor;
    app
}

fn press(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    app.edit_input(KeyEvent::new(code, modifiers));
}

#[test]
fn ctrl_backspace_deletes_word_by_word() {
    let text = "git commit -m fix";
    let mut app = app_with(text, text.len());
    let mut seen = Vec::new();
    while !app.input.text.is_empty() {
        press(&mut app, KeyCode::Backspace, KeyModifiers::CONTROL);
        seen.push(app.input.text.clone());
    }
    assert_eq!(
        seen,
        ["git commit -m ", "git commit -", "git commit ", "git ", ""]
    );
}

#[test]
fn terminal_variants_of_word_delete() {
    for (code, modifiers) in [
        (KeyCode::Char('h'), KeyModifiers::CONTROL),
        (KeyCode::Char('w'), KeyModifiers::CONTROL),
        (KeyCode::Backspace, KeyModifiers::ALT),
    ] {
        let mut app = app_with("cd src/main.rs", 14);
        press(&mut app, code, modifiers);
        assert_eq!(app.input.text, "cd src/main.", "{code:?} {modifiers:?}");
        assert_eq!(app.input.cursor_pos, 12);
    }
}

#[test]
fn word_jumps_stop_at_word_edges() {
    let text = "echo hello  world";
    let mut app = app_with(text, text.len());
    let mut stops = Vec::new();
    for _ in 0..4 {
        press(&mut app, KeyCode::Left, KeyModifiers::CONTROL);
        stops.push(app.input.cursor_pos);
    }
    assert_eq!(stops, [12, 5, 0, 0]);

    stops.clear();
    for _ in 0..4 {
        press(&mut app, KeyCode::Right, KeyModifiers::ALT);
        stops.push(app.input.cursor_pos);
    }
    assert_eq!(stops, [4, 10, 17, 17]);
}

#[test]
fn line_kills_and_jumps() {
    let mut app = app_with("hello world", 5);
    press(&mut app, KeyCode::Char('k'), KeyModifiers::CONTROL);
    assert_eq!(
        (app.input.text.as_str(), app.input.cursor_pos),
        ("hello", 5)
    );
    press(&mut app, KeyCode::Home, KeyModifiers::NONE);
    assert_eq!(app.input.cursor_pos, 0);
    press(&mut app, KeyCode::Char('e'), KeyModifiers::CONTROL);
    assert_eq!(app.input.cursor_pos, 5);
    press(&mut app, KeyCode::Char('u'), KeyModifiers::CONTROL);
    assert_eq!((app.input.text.as_str(), app.input.cursor_pos), ("", 0));
}

#[test]
fn forward_word_delete() {
    let mut app = app_with("one two three", 3);
    press(&mut app, KeyCode::Delete, KeyModifiers::CONTROL);
    assert_eq!(app.input.text, "one three");
    press(&mut app, KeyCode::Char('d'), KeyModifiers::ALT);
    assert_eq!(app.input.text, "one");
}

#[test]
fn multibyte_text_keeps_char_boundaries() {
    let mut app = App::new();
    for c in "héllo wörld".chars() {
        press(&mut app, KeyCode::Char(c), KeyModifiers::NONE);
    }
    assert_eq!(app.input.text, "héllo wörld");
    press(&mut app, KeyCode::Left, KeyModifiers::NONE);
    press(&mut app, KeyCode::Left, KeyModifiers::NONE);
    press(&mut app, KeyCode::Left, KeyModifiers::NONE);
    press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
    assert_eq!(app.input.text, "héllo wrld");
    press(&mut app, KeyCode::Backspace, KeyModifiers::CONTROL);
    assert_eq!(app.input.text, "héllo rld");
}

#[test]
fn newline_keys_are_shift_or_alt_enter_and_ctrl_j() {
    let cases = [
        (KeyCode::Enter, KeyModifiers::SHIFT, true),
        (KeyCode::Enter, KeyModifiers::ALT, true),
        (KeyCode::Char('j'), KeyModifiers::CONTROL, true),
        (KeyCode::Enter, KeyModifiers::NONE, false),
        (KeyCode::Enter, KeyModifiers::CONTROL, false),
        (KeyCode::Char('j'), KeyModifiers::NONE, false),
        (
            KeyCode::Char('j'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
            false,
        ),
    ];
    for (code, modifiers, expected) in cases {
        assert_eq!(
            is_newline_key(KeyEvent::new(code, modifiers)),
            expected,
            "{code:?} {modifiers:?}"
        );
    }
}

#[test]
fn cursor_moves_between_lines_at_the_same_column() {
    // "abc\nx\nhello": lines start at bytes 0, 4 and 6.
    let text = "abc\nx\nhello";
    assert_eq!(line_above(text, 9), Some(5), "clamped to the short line");
    assert_eq!(line_above(text, 5), Some(1));
    assert_eq!(line_above(text, 2), None, "first line");
    assert_eq!(line_below(text, 2), Some(5), "clamped to the short line");
    assert_eq!(line_below(text, 4), Some(6));
    assert_eq!(line_below(text, 8), None, "last line");
    assert_eq!(line_below("ab\n", 1), Some(3), "onto an empty last line");
    assert_eq!(line_above("é\nab", 4), Some(2), "columns count chars");
}

#[test]
fn up_and_down_follow_the_wrapped_rows_drawn() {
    // Wrapped at 8: "one two " / "three " / "four".
    let mut app = app_with("one two three four", 2);
    app.areas.input_wrap = Some(8);
    assert!(app.move_cursor_line(false));
    assert_eq!(app.input.cursor_pos, 10);
    assert!(app.move_cursor_line(false));
    assert_eq!(app.input.cursor_pos, 16);
    assert!(!app.move_cursor_line(false), "last row");
    assert!(app.move_cursor_line(true));
    assert_eq!(app.input.cursor_pos, 10);

    // Unwrapped, it is one line, so Up has nowhere to go.
    app.areas.input_wrap = None;
    assert!(!app.move_cursor_line(true));
}

#[test]
fn other_control_keys_are_not_typed() {
    let mut app = App::new();
    assert_eq!(
        app.edit_input(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL)),
        None
    );
    assert!(app.input.text.is_empty());
}

/// A key and the modifiers held with it.
type Chord = (KeyCode, KeyModifiers);
/// Where the cursor starts, the keys, then what is selected and where
/// the cursor ends.
type ShiftCase = (usize, &'static [Chord], Option<Range<usize>>, usize);

#[test]
fn shift_moves_select_from_where_the_cursor_was() {
    const S: KeyModifiers = KeyModifiers::SHIFT;
    const CS: KeyModifiers = S.union(KeyModifiers::CONTROL);
    const AS: KeyModifiers = S.union(KeyModifiers::ALT);
    const NONE: KeyModifiers = KeyModifiers::NONE;
    use KeyCode::{End, Home, Left, Right};
    // (cursor, keys, selected after, cursor after) in `one two three`
    let cases: [ShiftCase; 11] = [
        (13, &[(Left, S)], Some(12..13), 12),
        (13, &[(Left, S), (Left, S)], Some(11..13), 11),
        (13, &[(Left, CS)], Some(8..13), 8),
        (4, &[(Right, AS)], Some(4..7), 7),
        (4, &[(Home, S)], Some(0..4), 0),
        (4, &[(End, S)], Some(4..13), 13),
        (4, &[(End, S), (Home, S)], Some(0..4), 0),
        (4, &[(Right, S), (Left, S)], None, 4),
        (4, &[(End, S), (Left, NONE)], None, 4),
        (4, &[(End, S), (Right, NONE)], None, 13),
        (4, &[(Right, NONE), (Right, S)], Some(5..6), 6),
    ];
    for (cursor, keys, selected, after) in cases {
        let mut app = app_with("one two three", cursor);
        for &(code, modifiers) in keys {
            press(&mut app, code, modifiers);
        }
        assert_eq!(
            (app.input_selection(), app.input.cursor_pos),
            (selected.clone(), after),
            "{keys:?} from {cursor}"
        );
    }
}

#[test]
fn typing_replaces_what_shift_selected() {
    let mut app = app_with("one two three", 4);
    press(
        &mut app,
        KeyCode::Right,
        KeyModifiers::CONTROL | KeyModifiers::SHIFT,
    );
    press(&mut app, KeyCode::Char('2'), KeyModifiers::NONE);
    assert_eq!(app.input.text, "one 2 three");
    press(&mut app, KeyCode::Home, KeyModifiers::SHIFT);
    press(&mut app, KeyCode::Backspace, KeyModifiers::NONE);
    assert_eq!(
        (app.input.text.as_str(), app.input.cursor_pos),
        (" three", 0)
    );
}

#[test]
fn shift_up_and_down_select_by_row_then_to_the_ends() {
    let mut app = app_with("ab\ncde\nf", 6);
    let shift = |code| KeyEvent::new(code, KeyModifiers::SHIFT);
    app.handle_key(shift(KeyCode::Up));
    assert_eq!(
        (app.input_selection(), app.input.cursor_pos),
        (Some(2..6), 2)
    );
    app.handle_key(shift(KeyCode::Up));
    assert_eq!(
        (app.input_selection(), app.input.cursor_pos),
        (Some(0..6), 0)
    );
    app.handle_key(shift(KeyCode::Down));
    app.handle_key(shift(KeyCode::Down));
    app.handle_key(shift(KeyCode::Down));
    assert_eq!(
        (app.input_selection(), app.input.cursor_pos),
        (Some(6..8), 8)
    );
}
