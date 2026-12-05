//! A message sent in the native chat heads the view, a gap under the
//! body's top as the chat's first block sits scrolled to the top and a
//! jump leaves a block. Its reply streams in below it into the blank
//! held open under it, with the view still, until the reply and the gap
//! under it run past the bottom in pixels; then the chat follows its
//! end, a gap over the input, the message moved up by no more than the
//! reply grew. In a short chat, a long one and one scrolled up.

use super::native_chat::native;
use super::native_follow::{last_of, sent_from_scrolled_up, view, with_notes, ON};
use super::*;
use aura_ui_terminal::view::chat::BlockRole;

const NONE: ModifiersState = ModifiersState::empty();

/// The top of the message sent last, as painted, while it shows.
fn sent_top(stage: &Stage) -> Option<f32> {
    let sent = last_of(stage, BlockRole::User);
    stage.shell.painter.chat().top_of(sent)
}

/// Assert the message sent last heads the view, a gap under the body's
/// top, and is the one the view keeps there.
fn assert_heads_the_view(stage: &Stage) {
    let (top, _) = stage.shell.painter.chat().body();
    let at = sent_top(stage).expect("the sent message shows");
    let gap = stage.shell.metrics.cell.height;
    assert!(
        (at - top - gap).abs() < ON,
        "the sent message at {at}, the body's top at {top}"
    );
    let sent = last_of(stage, BlockRole::User);
    assert_eq!(view(stage).sent, Some(sent), "the message just sent");
}

/// Where the chat ends following its end: a gap over the body's bottom,
/// over the working line and the gap above it when there is one.
fn end_line(stage: &Stage) -> f32 {
    let (_, bottom) = stage.shell.painter.chat().body();
    let row = stage.shell.metrics.cell.height;
    let tail = view(stage).tail.len();
    #[allow(clippy::cast_precision_loss)]
    let working = if tail > 0 {
        (tail + 1) as f32 * row
    } else {
        0.0
    };
    bottom - working - row
}

/// Stream a reply of 60 paragraphs under the message just sent,
/// asserting each frame: first the message stays put with the reply
/// filling the blank under it, then, once the reply overflows, the chat
/// follows its end a gap over the bottom, the message moving up by no
/// more than a paragraph a frame.
fn stream_then_follow(stage: &mut Stage) {
    let at = sent_top(stage).expect("the sent message shows");
    let row = stage.shell.metrics.cell.height;
    stage.shell.commands([UiCommand::StartStreaming]);
    let (mut held, mut followed, mut was) = (0, 0, at);
    for i in 0..60 {
        let text = format!("\n\nline {i:02}");
        stage.shell.commands([UiCommand::AppendText(text)]);
        stage.draw();
        let reply = last_of(stage, BlockRole::Agent);
        let chat = stage.shell.painter.chat();
        let end = chat.bottom_of(reply).expect("the reply's end shows");
        let now = sent_top(stage);
        if now.is_some_and(|now| (now - at).abs() < ON) && !view(stage).following {
            held += 1;
            let below = chat.top_of(reply).is_none_or(|top| top > at);
            assert!(below, "line {i:02}: the reply under the message");
            assert!(end <= end_line(stage) + ON, "line {i:02}: blank under it");
            continue;
        }
        followed += 1;
        assert!(view(stage).following, "line {i:02}: following the end");
        let line = end_line(stage);
        assert!(
            (end - line).abs() < ON,
            "line {i:02}: the end {end}, not {line}"
        );
        let Some(now) = now else {
            continue;
        };
        assert!(now <= was + ON, "line {i:02}: the message went down");
        assert!(was - now <= 3.0 * row, "line {i:02}: jumped {}", was - now);
        was = now;
    }
    assert!(held >= 3, "the reply filled in under the message: {held}");
    assert!(followed > 0, "the chat follows once the reply overflows");
}

#[test]
fn in_a_short_chat_the_sent_message_heads_the_view_with_blank_below() {
    let mut stage = native();
    stage.type_text("fix the login bug");
    stage.key(NONE, Press::of(NamedKey::Enter));
    stage.draw();
    stage.draw();
    assert_heads_the_view(&stage);
    let (_, bottom) = stage.shell.painter.chat().body();
    let sent = last_of(&stage, BlockRole::User);
    let end = stage.shell.painter.chat().bottom_of(sent).expect("painted");
    assert!(end < bottom - ON, "blank under it");
    stream_then_follow(&mut stage);
}

#[test]
fn in_a_long_chat_the_sent_message_heads_the_view_then_the_reply_is_followed() {
    let mut stage = with_notes();
    stage.type_text("fix the login bug");
    stage.key(NONE, Press::of(NamedKey::Enter));
    stage.draw();
    stage.draw();
    assert_heads_the_view(&stage);
    stream_then_follow(&mut stage);
}

#[test]
fn sent_while_scrolled_up_the_message_still_comes_to_the_top() {
    let mut stage = sent_from_scrolled_up();
    assert_heads_the_view(&stage);
    stream_then_follow(&mut stage);
}
