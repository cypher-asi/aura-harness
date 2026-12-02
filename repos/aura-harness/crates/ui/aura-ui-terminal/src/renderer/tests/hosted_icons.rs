//! The chat column's icons with the front end drawing them itself
//! ([`crate::App::set_host_icons`]): each takes the cell its plain glyph
//! takes, holding the icon's private-use character instead, and nothing
//! else on screen moves.

use super::*;
use crate::components::{Message, MessageRole};
use crate::events::{QueuedItemView, TodoState, UiCommand};
use crate::Icon;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEventKind};
use ratatui::buffer::Buffer;

/// The screen `setup` makes, drawn 120 columns wide with the plain glyphs
/// and with hosted icons.
fn twin(setup: impl Fn(&mut crate::App)) -> (Buffer, Buffer) {
    let mut plain = crate::App::new();
    setup(&mut plain);
    let mut hosted = crate::App::new();
    hosted.set_host_icons(true);
    setup(&mut hosted);
    (
        render_buffer(&mut plain, 120),
        render_buffer(&mut hosted, 120),
    )
}

/// The icons the hosted screen draws where the plain one has their
/// glyphs, failing on any other cell that differs.
fn icons_in_place(plain: &Buffer, hosted: &Buffer) -> Vec<Icon> {
    assert_eq!(plain.area, hosted.area);
    let mut found = Vec::new();
    for y in 0..plain.area.height {
        for x in 0..plain.area.width {
            let (was, is) = (plain[(x, y)].symbol(), hosted[(x, y)].symbol());
            if was == is {
                continue;
            }
            let icon = is.chars().next().and_then(Icon::from_char);
            let icon = icon.unwrap_or_else(|| panic!("({x}, {y}): {was:?} became {is:?}"));
            assert_eq!(was, icon.fallback(), "({x}, {y}): {icon:?}");
            found.push(icon);
        }
    }
    found
}

fn assert_has(found: &[Icon], wanted: &[Icon]) {
    for icon in wanted {
        assert!(found.contains(icon), "{icon:?} missing from {found:?}");
    }
}

#[test]
fn the_queue_panels_actions_and_toggle_are_hosted_in_place() {
    let (plain, hosted) = twin(|app| {
        app.process_command(UiCommand::SetQueue(vec![QueuedItemView {
            id: 1,
            text: "message".into(),
            editable: true,
        }]));
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT));
    });
    let found = icons_in_place(&plain, &hosted);
    assert_has(
        &found,
        &[Icon::Send, Icon::Edit, Icon::Close, Icon::Subtract],
    );
}

#[test]
fn the_todo_drawers_maximize_button_is_hosted_in_place() {
    let (plain, hosted) = twin(|app| {
        app.process_command(UiCommand::SetTodos(vec![
            todo("Write the parser", TodoState::InProgress),
            todo("Test it", TodoState::Pending),
        ]));
    });
    assert_has(&icons_in_place(&plain, &hosted), &[Icon::Maximize]);
}

#[test]
fn an_inbox_message_and_a_code_blocks_copy_button_are_hosted_in_place() {
    let header = crate::inbox::header(
        crate::inbox::InboxKind::Assignment,
        "3f9a",
        "PRC1",
        "#site coordinator",
        "Fix the tokenizer",
    );
    let (plain, hosted) = twin(|app| {
        app.add_message(Message::new(
            MessageRole::User,
            &format!("{header}\n\nThe last token is dropped."),
        ));
        app.add_message(Message::new(
            MessageRole::Assistant,
            "Run this:\n\n```bash\nls\n```",
        ));
    });
    assert_has(&icons_in_place(&plain, &hosted), &[Icon::Inbox, Icon::Copy]);
}

#[test]
fn a_hosted_copy_button_still_copies_its_code() {
    let mut app = crate::App::new();
    app.set_host_icons(true);
    app.add_message(Message::new(
        MessageRole::Assistant,
        "Run this:\n\n```bash\nls -la\n```",
    ));
    let buffer = render_buffer(&mut app, 120);
    let button = format!("{} Copy", Icon::Copy.hosted());
    let row = row_of(&buffer, &button);
    let (column, _) = find_cell(&buffer, row, &button).expect("the button");
    for kind in [
        MouseEventKind::Down(MouseButton::Left),
        MouseEventKind::Up(MouseButton::Left),
    ] {
        mouse_at(&mut app, kind, (column, row));
    }
    assert!(app.copy_pending(), "the click asked for a copy");
    let buffer = render_buffer(&mut app, 120);
    assert_eq!(app.take_copy_text(&buffer).as_deref(), Some("ls -la"));
}
