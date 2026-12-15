//! Replying from the chat the window draws: a right click on a message
//! offers Reply, which shows the reply card over the input; its close
//! button cancels the reply, and the next message sent carries the quote.

use super::native_chat::{native, spot};
use super::queue_menu::click_over_lists;
use super::support::{cell_of, click_glyph, row_of};
use super::*;
use crate::chat::hits::ChatHit;
use aura_ui::events::UiEvent;
use aura_ui::icon::Icon;

const NONE: ModifiersState = ModifiersState::empty();

fn right_press(stage: &mut Stage, at: Point) {
    stage.shell.pointer_moved(at);
    stage.shell.button(MouseButton::Right, true, stage.now);
    stage.shell.button(MouseButton::Right, false, stage.now);
    stage.draw();
}

/// The native stage with Reply picked on the first text painted: the
/// user's message `see [image 1] and [file 1]`.
fn replying() -> Stage {
    let mut stage = native();
    let text = spot(&stage, |hit| matches!(hit, ChatHit::Text { .. }));
    right_press(&mut stage, text);
    let menu = stage.shell.text();
    assert!(menu.contains("Reply"), "the menu offers Reply:\n{menu}");
    let reply = cell_of(&stage, "Reply").expect("the item is drawn");
    click_over_lists(&mut stage, reply);
    stage
}

#[test]
fn reply_on_a_message_shows_the_card_over_the_input() {
    let stage = replying();
    let text = stage.shell.text();
    assert!(text.contains("Replying to"), "the card:\n{text}");
    let card = row_of(&stage, "Replying to");
    let tui = &stage.shell.tabs.front().tui;
    let input = tui.hosted_input().expect("the input handed over");
    assert!(card < input.text.y, "the card is above the input:\n{text}");
}

#[test]
fn the_cards_close_button_cancels_the_reply() {
    let mut stage = replying();
    let row = row_of(&stage, "Replying to");
    click_glyph(&mut stage, row, Icon::Close.glyph(true));
    stage.draw();
    let text = stage.shell.text();
    assert!(!text.contains("Replying to"), "the card is gone:\n{text}");
}

#[test]
fn the_next_message_sent_carries_the_quote_and_the_card_goes() {
    let mut stage = replying();
    while stage.events.try_recv().is_ok() {}
    stage.type_text("thanks");
    stage.key(NONE, Press::of(NamedKey::Enter));
    stage.draw();
    let mut sent = Vec::new();
    while let Ok(event) = stage.events.try_recv() {
        sent.push(event);
    }
    let text = sent.iter().find_map(|event| match event {
        UiEvent::UserMessage { text, .. } => Some(text.to_string()),
        _ => None,
    });
    let text = text.unwrap_or_else(|| panic!("a message: {sent:?}"));
    let replied = aura_ui::reply::split(&text).unwrap_or_else(|| panic!("a reply: {text}"));
    assert_eq!(replied.body, "thanks");
    assert_eq!(replied.author, "You", "{text}");
    assert_eq!(replied.excerpt(), "see [image 1] and [file 1]", "{text}");
    let shown = stage.shell.text();
    assert!(!shown.contains("Replying to"), "the card is gone:\n{shown}");
}
