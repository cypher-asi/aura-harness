//! A message sent in the native chat heads the view, a gap under the
//! body's top as a jump leaves a block, and its reply streams in below it
//! with the view still, in a short chat (blank under the end) and in a
//! long one (the reply running on past the bottom).

use super::native_chat::native;
use super::native_follow::{last_of, sent_from_scrolled_up, view, ON};
use super::*;
use aura_ui_terminal::view::chat::BlockRole;

const NONE: ModifiersState = ModifiersState::empty();

/// The top of the message sent last, as painted.
fn sent_top(stage: &Stage) -> f32 {
    let sent = last_of(stage, BlockRole::User);
    let chat = stage.shell.painter.chat();
    chat.top_of(sent).expect("the sent message shows")
}

/// Assert the message sent last heads the view: on the body's top, or
/// at most a gap under it.
fn assert_heads_the_view(stage: &Stage) {
    let (top, _) = stage.shell.painter.chat().body();
    let at = sent_top(stage);
    let gap = stage.shell.metrics.cell.height;
    assert!(
        at >= top - ON && at <= top + gap + ON,
        "the sent message at {at}, the body's top at {top}"
    );
    assert!(view(stage).held, "held at the top");
    assert!(!view(stage).following, "not following the end");
}

/// Stream a reply of 60 lines, asserting after each that the sent
/// message stays where it was.
fn stream_under_the_message(stage: &mut Stage) {
    let at = sent_top(stage);
    stage.shell.commands([UiCommand::StartStreaming]);
    for i in 0..60 {
        let text = format!("\n\nline {i:02}");
        stage.shell.commands([UiCommand::AppendText(text)]);
        stage.draw();
        let now = sent_top(stage);
        assert!((now - at).abs() < ON, "line {i:02}: {now}, was {at}");
        let reply = last_of(stage, BlockRole::Agent);
        let chat = stage.shell.painter.chat();
        let below = chat.top_of(reply).is_none_or(|top| top > now);
        assert!(below, "line {i:02}: the reply under the message");
    }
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
    stream_under_the_message(&mut stage);
}

#[test]
fn in_a_long_chat_the_sent_message_heads_the_view_as_the_reply_streams() {
    let mut stage = sent_from_scrolled_up();
    assert_heads_the_view(&stage);
    stream_under_the_message(&mut stage);
    assert_heads_the_view(&stage);
}
