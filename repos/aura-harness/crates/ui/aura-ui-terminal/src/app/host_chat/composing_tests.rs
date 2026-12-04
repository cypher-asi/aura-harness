//! Text an input method composes, wrapped with the typed text while the
//! front end hosts the chat (B3 of `docs/desktop-native-chat-ime.md`).

use super::tests::{chat, draw, text_of};
use super::*;
use crate::app::AppState;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

const NIHON: &str = "\u{306b}\u{307b}\u{3093}"; // にほん

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE));
    }
}

fn hosted(app: &mut App) -> crate::view::chat::HostedInput {
    draw(app);
    app.hosted_input().expect("handed over").clone()
}

#[test]
fn a_composition_is_set_in_at_the_cursor_and_takes_the_caret() {
    let mut app = chat();
    app.set_host_chat(true);
    typed(&mut app, "ab");
    app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE));
    app.set_input_composing(Some((NIHON, Some(3))));
    let input = hosted(&mut app);
    assert_eq!(input.rows.len(), 1);
    let row = &input.rows[0];
    assert_eq!(row.text(), format!("a{NIHON}b"));
    assert_eq!(row.composing, Some(1..1 + NIHON.len()));
    assert_eq!(input.caret, Some((0, 4)), "after its first character");
    assert_eq!(app.input(), "ab", "nothing typed");

    // Its caret past or inside a character: at or before it.
    app.set_input_composing(Some((NIHON, Some(99))));
    assert_eq!(hosted(&mut app).caret, Some((0, 1 + NIHON.len())));
    app.set_input_composing(Some((NIHON, Some(4))));
    assert_eq!(hosted(&mut app).caret, Some((0, 4)));

    app.set_input_composing(None);
    let input = hosted(&mut app);
    assert_eq!(input.rows[0].text(), "ab");
    assert_eq!(input.rows[0].composing, None);
    assert_eq!(input.caret, Some((0, 1)));
}

#[test]
fn a_long_composition_wraps_and_grows_the_box() {
    let mut app = chat();
    app.set_host_chat(true);
    typed(&mut app, "start ");
    let before = hosted(&mut app);
    let long = "\u{3042}".repeat(120);
    app.set_input_composing(Some((&long, None)));
    let input = hosted(&mut app);
    assert!(input.rows.len() > 2, "{} rows", input.rows.len());
    assert!(input.text.height > before.text.height, "the box grew");
    let composed: String = (input.rows.iter())
        .filter_map(|row| {
            row.composing
                .clone()
                .map(|bytes| row.text()[bytes].to_string())
        })
        .collect();
    assert_eq!(composed, long);
    for row in &input.rows[1..] {
        assert_eq!(row.start, "start ".len(), "composed chars aren't typed");
    }
    let last = input.rows.len() - 1;
    let end = input.rows[last].text().len();
    assert_eq!(input.caret, Some((last, end)), "at its end");
    app.set_input_composing(None);
    assert_eq!(hosted(&mut app).rows.len(), 1, "the rows given back");
}

#[test]
fn the_placeholder_goes_while_composing() {
    let mut app = chat();
    app.set_host_chat(true);
    assert!(hosted(&mut app).placeholder.is_some());
    app.set_input_composing(Some((NIHON, None)));
    let input = hosted(&mut app);
    assert_eq!(input.placeholder, None);
    assert_eq!(input.rows[0].text(), NIHON);
}

#[test]
fn a_masked_prompt_and_the_grid_never_show_it() {
    let mut app = chat();
    app.set_input_composing(Some((NIHON, None)));
    let buffer = draw(&mut app);
    assert!(!text_of(&buffer).contains(NIHON), "not hosted: not drawn");

    let mut app = chat();
    app.set_host_chat(true);
    app.chat_state = AppState::LoginPassword;
    typed(&mut app, "pw");
    app.set_input_composing(Some((NIHON, None)));
    let buffer = draw(&mut app);
    assert!(!text_of(&buffer).contains(NIHON));
    if let Some(input) = app.hosted_input() {
        assert!(input.rows.iter().all(|row| row.composing.is_none()));
        assert!(!input.rows.iter().any(|row| row.text().contains(NIHON)));
    }
}
