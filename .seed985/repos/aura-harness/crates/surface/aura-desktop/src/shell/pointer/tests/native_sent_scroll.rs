//! After a message is sent in the native chat, the chat still scrolls
//! both ways: up into what came before it and back down, whether its
//! reply is still streaming, has filled the view or has finished.

use super::native_follow::{last_of, view, with_notes};
use super::*;
use aura_ui_terminal::view::chat::BlockRole;

const NONE: ModifiersState = ModifiersState::empty();

/// The top of the message sent last, as painted, while it shows.
fn sent_top(stage: &Stage) -> Option<f32> {
    let sent = last_of(stage, BlockRole::User);
    stage.shell.painter.chat().top_of(sent)
}

/// [`with_notes`] with a message typed and sent with Enter.
fn sent() -> Stage {
    let mut stage = with_notes();
    stage.type_text("fix the login bug");
    stage.key(NONE, Press::of(NamedKey::Enter));
    stage.draw();
    stage.draw();
    stage
}

/// Scroll the chat `rows` up (down when negative) as the wheel does, and
/// draw.
fn wheel(stage: &mut Stage, rows: isize) {
    stage.shell.tabs.front_mut().tui.scroll_chat_rows(rows);
    stage.draw();
    stage.draw();
}

/// Assert three rows up moves the sent message down, and three rows back
/// down brings it back where it was.
fn assert_scrolls_both_ways(stage: &mut Stage, what: &str) {
    let at = sent_top(stage).expect("the sent message shows");
    let row = stage.shell.metrics.cell.height;
    wheel(stage, 3);
    let up = sent_top(stage).expect("still shown");
    assert!(
        up > at + row,
        "{what}: up moved the message from {at} to {up}"
    );
    wheel(stage, -3);
    let back = sent_top(stage).expect("still shown");
    assert!(
        back < up - row,
        "{what}: down moved the message from {up} to {back}"
    );
}

#[test]
fn just_sent_the_chat_scrolls_up_and_back_down() {
    let mut stage = sent();
    assert_scrolls_both_ways(&mut stage, "just sent");
}

#[test]
fn with_a_short_reply_finished_the_chat_scrolls_up_and_back_down() {
    let mut stage = sent();
    stage.shell.commands([
        UiCommand::StartStreaming,
        UiCommand::AppendText("done".into()),
        UiCommand::Complete,
    ]);
    stage.draw();
    stage.draw();
    assert_scrolls_both_ways(&mut stage, "short reply");
}

#[test]
fn once_the_reply_is_followed_the_chat_scrolls_up_and_back_down() {
    let mut stage = sent();
    let at = sent_top(&stage).expect("the sent message shows");
    stage.shell.commands([UiCommand::StartStreaming]);
    for i in 0..60 {
        let text = format!("\n\nline {i:02}");
        stage.shell.commands([UiCommand::AppendText(text)]);
        stage.draw();
        if sent_top(&stage).is_none_or(|now| now < at - 1.0) {
            break;
        }
    }
    assert!(view(&stage).following, "following the end");
    let up = sent_top(&stage).is_none_or(|now| now < at - 1.0);
    assert!(up, "the reply reached the runway");
    assert_scrolls_both_ways(&mut stage, "followed");
}
