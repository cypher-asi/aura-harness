//! SWARM keeps the input box away as TERMINAL does: the chat panel runs
//! down to the footer, which stays; Esc, a typed character or a key that
//! would change the draft brings the box back with the keys in it; the
//! keys that would act on the hidden draft unseen do nothing to it.

use super::*;
use crate::app::swarm::tests::channel_app;
use crate::app::{ChatTab, PaneTab};
use crossterm::event::{KeyCode, KeyEvent};

const WIDTH: u16 = 140;
const HEIGHT: u16 = 30;

/// The open channel on SWARM.
fn on_swarm() -> crate::App {
    let mut app = channel_app();
    app.select_pane_tab(PaneTab::Chat(ChatTab::Swarm));
    app
}

/// The symbol in `row` at `column`.
fn at(rows: &[String], row: usize, column: usize) -> Option<char> {
    rows[row].chars().nth(column)
}

#[test]
fn swarm_minimizes_the_box_and_keeps_the_footer() {
    let mut app = on_swarm();
    app.select_pane_tab(PaneTab::Chat(ChatTab::Chat));
    let chat = render_rows_sized(&mut app, WIDTH, HEIGHT);
    let left = chat_panel(&chat).1;
    let input = chat.len() - INPUT_FROM_BOTTOM;
    assert_eq!(at(&chat, input - 1, left), Some('├'), "chat: the box");
    assert!(chat[input].contains("+  "), "{:?}", chat[input]);
    assert!(app.input_slot().and_then(|slot| slot.rule).is_some());

    app.select_pane_tab(PaneTab::Chat(ChatTab::Swarm));
    let swarm = render_rows_sized(&mut app, WIDTH, HEIGHT);
    let screen = swarm.join("\n");
    assert!(!swarm[input].contains("+  "), "no prompt:\n{screen}");
    assert_ne!(at(&swarm, input - 1, left), Some('├'), "{screen}");
    // The panel runs down to the row the box's border was on.
    assert_eq!(at(&swarm, input, left), Some('│'), "{screen}");
    assert_eq!(at(&swarm, input + 1, left), Some('└'), "{screen}");
    assert_eq!(swarm[input + 2..], chat[input + 2..], "the footer stays");
    let slot = app.input_slot().expect("a chat column");
    assert_eq!(slot.rule, None, "no box to slide");
    let drawn = app.areas.input.map_or(0, |area| area.height);
    assert_eq!(drawn, 0, "no input on screen to click");
}

#[test]
fn esc_on_swarm_brings_the_box_back_with_the_keys_in_it() {
    let mut app = on_swarm();
    render_rows_sized(&mut app, WIDTH, HEIGHT);
    app.handle_key(KeyEvent::from(KeyCode::Esc));
    assert_eq!(app.chat_tab(), ChatTab::Chat);
    type_text(&mut app, "hi");
    let (rows, (_, y)) = render_with_cursor(&mut app, WIDTH);
    let input = rows.len() - INPUT_FROM_BOTTOM;
    assert!(rows[input].contains("hi"), "{:?}", rows[input]);
    assert_eq!(usize::from(y), input, "the cursor is in the box");
}

#[test]
fn typing_on_swarm_brings_the_box_back_and_types_into_it() {
    let mut app = on_swarm();
    render_rows_sized(&mut app, WIDTH, HEIGHT);
    type_text(&mut app, "h");
    assert_eq!(app.chat_tab(), ChatTab::Chat, "the box is back");
    assert_eq!(app.input(), "h", "the key went into it");
    let (rows, (_, y)) = render_with_cursor(&mut app, WIDTH);
    let input = rows.len() - INPUT_FROM_BOTTOM;
    assert!(rows[input].contains("+  h"), "{:?}", rows[input]);
    assert_eq!(usize::from(y), input, "the cursor is in the box");
}

#[test]
fn the_hidden_draft_is_never_changed_or_sent_unseen() {
    let mut app = on_swarm();
    app.select_pane_tab(PaneTab::Chat(ChatTab::Chat));
    type_text(&mut app, "draft");
    app.select_pane_tab(PaneTab::Chat(ChatTab::Swarm));
    render_rows_sized(&mut app, WIDTH, HEIGHT);

    for key in [KeyCode::Left, KeyCode::Home, KeyCode::Up] {
        app.handle_key(KeyEvent::from(key));
        assert_eq!(app.chat_tab(), ChatTab::Swarm, "{key:?} does nothing");
        assert_eq!(app.cursor_pos(), "draft".len(), "{key:?}");
    }
    for key in [KeyCode::Enter, KeyCode::Backspace, KeyCode::Delete] {
        app.select_pane_tab(PaneTab::Chat(ChatTab::Swarm));
        app.handle_key(KeyEvent::from(key));
        assert_eq!(app.chat_tab(), ChatTab::Chat, "{key:?} brings the box");
        assert_eq!(app.input(), "draft", "{key:?} left the draft, unsent");
    }
}
