//! The sidekick's chat in the column right of the note: typed into the
//! chat's own input box, which a front end that hosts the chat draws
//! itself.

use super::*;

/// Notes with `Plan.md` open and its chat with agent `ab…` on screen,
/// the keys in the chat.
pub(super) fn chatting() -> (App, Receiver<UiEvent>, String) {
    let (mut app, mut rx) = editing("# Plan\n- a\n");
    app.notes_key(ctrl('k'));
    let agent = "ab".repeat(32);
    app.process_command(UiCommand::Notes(NotesUpdate::ChatStarted {
        note: note("Plan.md"),
        agent: agent.clone(),
    }));
    app.cmd_set_active_agent(&agent);
    events(&mut rx);
    (app, rx, agent)
}

fn inside(outer: ratatui::layout::Rect, inner: ratatui::layout::Rect) -> bool {
    inner.x >= outer.x
        && inner.y >= outer.y
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

#[test]
fn typing_in_the_chat_fills_its_input_box_under_the_conversation() {
    let (mut app, _rx, _) = chatting();
    for c in "tidy it".chars() {
        app.notes_key(key(KeyCode::Char(c)));
    }
    app.notes_key(key(KeyCode::Left));
    app.notes_key(key(KeyCode::Backspace));
    assert_eq!(app.input(), "tidy t", "the input's own editing");
    let drawn = screen(&mut app);
    assert!(drawn.contains("tidy t"), "{drawn}");
    assert!(drawn.contains("Ctrl+T attach"), "{drawn}");
    let side = app.shell.notes.side.area.expect("the column");
    let input = app.areas.input.expect("the input box drawn");
    assert!(inside(side, input), "{input:?} in {side:?}");
}

#[test]
fn ctrl_t_says_under_the_box_that_the_note_goes_with_the_message() {
    let (mut app, _rx, _) = chatting();
    app.notes_key(ctrl('t'));
    assert!(screen(&mut app).contains("Plan.md attached"));
    app.notes_key(ctrl('t'));
    assert!(!screen(&mut app).contains("Plan.md attached"));
}

#[test]
fn esc_goes_back_to_the_note_and_keeps_the_draft() {
    let (mut app, mut rx, _) = chatting();
    app.notes_key(key(KeyCode::Char('x')));
    app.notes_key(key(KeyCode::Esc));
    assert_eq!(app.shell.notes.focus, NotesFocus::Editor);
    assert_eq!(app.input(), "x");
    // The next key is the note's.
    app.notes_key(key(KeyCode::Char('y')));
    assert_eq!(app.input(), "x");
    assert_eq!(edits(&mut rx).len(), 1);
}

#[test]
fn enter_on_an_empty_box_sends_nothing() {
    let (mut app, mut rx, _) = chatting();
    app.notes_key(key(KeyCode::Enter));
    assert!(!events(&mut rx)
        .iter()
        .any(|e| matches!(e, UiEvent::UserMessage { .. })));
}

#[test]
fn a_hosted_chat_hands_over_both_the_conversation_and_the_input_in_the_column() {
    let (mut app, _rx, _) = chatting();
    app.process_command(UiCommand::ShowMessage(aura_ui::events::MessageData::new(
        crate::components::MessageRole::Assistant,
        "I can tidy it.",
    )));
    app.set_host_chat(true);
    app.notes_key(key(KeyCode::Char('h')));
    screen(&mut app);
    let side = app.shell.notes.side.area.expect("the column");
    let input = app.hosted_input().expect("the input handed over");
    assert!(inside(side, input.text), "{:?} in {side:?}", input.text);
    assert_eq!(input.rows[0].text(), "h");
    let chat = app.chat_view().expect("the conversation handed over");
    assert!(inside(side, chat.body), "{:?} in {side:?}", chat.body);
    assert!(chat.body.bottom() <= input.text.y);
    // An input method composes into the chat's box while it has the keys.
    app.set_input_composing(Some(("\u{306b}", None)));
    assert!(app.input_composing().is_some());
    assert_eq!(app.text_caret(), None, "no cell-drawn caret");
}

#[test]
fn without_the_chat_on_screen_the_column_has_no_input_box() {
    let (mut app, _rx) = editing("text");
    app.set_host_chat(true);
    screen(&mut app);
    assert!(app.hosted_input().is_none());
    assert!(screen(&mut app).contains("Ctrl+K: chat about"));
}

#[test]
fn the_wheel_over_the_column_scrolls_the_chat() {
    let (mut app, _rx, _) = chatting();
    for i in 0..60 {
        app.process_command(UiCommand::ShowMessage(aura_ui::events::MessageData::new(
            crate::components::MessageRole::Assistant,
            format!("line {i}"),
        )));
    }
    screen(&mut app);
    let side = app.shell.notes.side.area.expect("the column");
    app.handle_mouse(crossterm::event::MouseEvent {
        kind: crossterm::event::MouseEventKind::ScrollUp,
        column: side.x + 4,
        row: side.y + 5,
        modifiers: KeyModifiers::empty(),
    });
    assert!(app.scroll_offset() > 0, "the chat scrolled up");
    assert_eq!(app.shell.notes.note.as_ref().unwrap().editor.scroll, 0);
}
