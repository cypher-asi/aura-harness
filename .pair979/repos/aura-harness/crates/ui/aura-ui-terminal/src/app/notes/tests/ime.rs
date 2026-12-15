//! Typing into Notes through an input method: the composition shows at
//! the caret, is never typed into the note, and the caret's cell is
//! handed to the front end.

use super::*;
use ratatui::buffer::Buffer;
use ratatui::style::Modifier;

/// Draw `app` on a 100 × 30 screen; the buffer.
pub(super) fn drawn(app: &mut App) -> Buffer {
    let backend = ratatui::backend::TestBackend::new(100, 30);
    let mut terminal = ratatui::Terminal::new(backend).expect("backend");
    // The frame's own buffer: a backend skips a wide char's second cell.
    let frame = terminal
        .draw(|frame| crate::render(frame, app, &crate::Theme::default()))
        .expect("draw");
    frame.buffer.clone()
}

pub(super) fn row_text(buffer: &Buffer, y: u16) -> String {
    let mut text = String::new();
    let mut x = 0;
    while x < buffer.area.width {
        let symbol = buffer[(x, y)].symbol();
        text.push_str(symbol);
        // A wide char's second cell holds nothing of its own.
        x += u16::try_from(unicode_width::UnicodeWidthStr::width(symbol).max(1)).unwrap_or(1);
    }
    text
}

/// The column of the cell showing `symbol` on row `y`.
fn column_of(buffer: &Buffer, y: u16, symbol: &str) -> u16 {
    (0..buffer.area.width)
        .find(|&x| buffer[(x, y)].symbol() == symbol)
        .expect("shown")
}

#[test]
fn a_composition_shows_at_the_caret_underlined_and_is_not_typed() {
    let (mut app, mut rx) = editing("call ana");
    app.notes_key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    app.notes_key(key(KeyCode::Char(' ')));
    edits(&mut rx);
    app.set_input_composing(Some(("\u{306b}\u{307b}", Some(3))));
    let buffer = drawn(&mut app);
    let caret = app.text_caret().expect("the editor's caret");
    let row = row_text(&buffer, caret.y);
    assert!(row.contains("call ana \u{306b}\u{307b}"), "{row}");
    assert_eq!(note_text(&app), "call ana ", "nothing typed");
    assert!(edits(&mut rx).is_empty(), "the session hears nothing");
    // Its caret is after the first of the two wide chars.
    let start = column_of(&buffer, caret.y, "\u{306b}");
    assert_eq!(caret.x, start + 2);
    // Each wide char's cell; its second cell belongs to it.
    for x in [start, start + 2] {
        assert!(
            buffer[(x, caret.y)].modifier.contains(Modifier::UNDERLINED),
            "cell {x} is underlined"
        );
    }
    assert!(!buffer[(start - 1, caret.y)]
        .modifier
        .contains(Modifier::UNDERLINED));
}

#[test]
fn a_commit_types_once_and_the_composition_goes() {
    let (mut app, mut rx) = editing("");
    app.set_input_composing(Some(("\u{65e5}", None)));
    drawn(&mut app);
    // The front end ends the composition, then types what was committed.
    app.set_input_composing(None);
    app.notes_key(key(KeyCode::Char('\u{65e5}')));
    let buffer = drawn(&mut app);
    assert_eq!(note_text(&app), "\u{65e5}");
    assert_eq!(edits(&mut rx).len(), 1);
    let caret = app.text_caret().unwrap();
    assert_eq!(row_text(&buffer, caret.y).matches('\u{65e5}').count(), 1);
}

#[test]
fn a_composition_replaces_the_selection_only_in_the_view() {
    let (mut app, _rx) = editing("pick this");
    app.notes_key(KeyEvent::new(KeyCode::End, KeyModifiers::CONTROL));
    for _ in 0..4 {
        app.notes_key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT));
    }
    app.set_input_composing(Some(("\u{e9}", None)));
    let shown = screen(&mut app);
    assert!(shown.contains("pick \u{e9}"), "{shown}");
    assert!(!shown.contains("pick this"));
    assert_eq!(note_text(&app), "pick this");
}

#[test]
fn markers_typed_inside_a_composition_stay_shown() {
    let (mut app, _rx) = editing("");
    app.set_input_composing(Some(("**x**", None)));
    assert!(screen(&mut app).contains("**x**"));
}

#[test]
fn only_a_field_that_takes_text_has_a_caret_for_the_input_method() {
    let (mut app, _rx) = editing("text");
    screen(&mut app);
    assert!(app.text_caret().is_some(), "the editor");
    app.shell.notes.focus = NotesFocus::List;
    screen(&mut app);
    assert_eq!(app.text_caret(), None, "the list takes no text");
    app.shell.notes.focus = NotesFocus::Editor;
    app.process_command(UiCommand::Notes(NotesUpdate::Conflict {
        note: note("Plan.md"),
        theirs: "theirs".into(),
    }));
    screen(&mut app);
    assert_eq!(app.text_caret(), None, "a conflict takes no text");
}

#[test]
fn the_search_row_shows_a_composition_before_its_bar() {
    let (mut app, mut rx) = with_notes();
    app.notes_key(key(KeyCode::Char('/')));
    app.notes_key(key(KeyCode::Char('a')));
    app.set_input_composing(Some(("\u{e8}", None)));
    let buffer = drawn(&mut app);
    let caret = app.text_caret().expect("the search row's caret");
    let row = row_text(&buffer, caret.y);
    assert!(row.contains("a\u{e8}\u{258f}"), "{row}");
    assert_eq!(buffer[(caret.x, caret.y)].symbol(), "\u{258f}");
    assert_eq!(app.shell.notes.query, "a", "not typed");
    requests(&mut rx);
}

#[test]
fn the_chat_input_shows_no_composition_while_notes_has_the_keys() {
    let (mut app, _rx) = editing("");
    app.set_host_chat(true);
    app.set_input_composing(Some(("\u{306b}", None)));
    assert!(app.input_composing().is_none());
    app.shell.notes.focus = NotesFocus::List;
    assert!(app.input_composing().is_some());
}

#[test]
fn wide_chars_show_whole_in_the_editor() {
    let (mut app, _rx) = editing("x\u{65e5}y \u{e9}t\u{e9}");
    let buffer = drawn(&mut app);
    let caret = app.text_caret().unwrap();
    let row = row_text(&buffer, caret.y);
    assert!(row.contains("x\u{65e5}y \u{e9}t\u{e9}"), "{row}");
}
