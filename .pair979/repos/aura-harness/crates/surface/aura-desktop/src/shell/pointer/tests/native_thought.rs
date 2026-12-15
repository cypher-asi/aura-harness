//! The running thought's toggle row in the native chat: under the
//! preview the window paints in the working line's tail, a click on
//! `show all thinking` opens the whole thought in the conversation and
//! the row turns into `hide thinking`, which folds it back.

use super::native_chat::{click, native};
use super::native_follow::view;
use super::*;
use crate::chat::hits::ChatHit;

/// The tail's last row, as text.
fn toggle_row(stage: &Stage) -> String {
    let last = view(stage).tail.last().expect("a tail");
    last.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// Click the toggle row where it was last painted.
fn click_toggle(stage: &mut Stage) {
    let chat = stage.shell.painter.chat();
    let at = chat.thought_point().expect("the toggle row is painted");
    assert!(
        matches!(chat.hit(at), Some(ChatHit::Thought { .. })),
        "the row is under the pointer"
    );
    click(stage, at);
    stage.draw();
    stage.draw();
}

/// What the conversation's blocks read on screen.
fn shown(stage: &Stage) -> String {
    stage.shell.painter.chat().shown_text(&view(stage).doc)
}

#[test]
fn show_all_thinking_opens_the_thought_in_the_chat_and_hide_folds_it() {
    let mut stage = native();
    let thought: String = (1..=12).map(|i| format!("line {i:02}\n")).collect();
    stage.shell.commands([
        UiCommand::TurnStarted { prompt: None },
        UiCommand::StartThinking,
        UiCommand::AppendThinking(thought),
    ]);
    stage.draw();
    stage.draw();
    assert!(toggle_row(&stage).ends_with("show all thinking"));
    assert!(!shown(&stage).contains("line 12"), "a preview only");

    click_toggle(&mut stage);
    assert!(toggle_row(&stage).ends_with("hide thinking"));
    assert!(shown(&stage).contains("line 12"), "{}", shown(&stage));

    click_toggle(&mut stage);
    assert!(toggle_row(&stage).ends_with("show all thinking"));
    assert!(!shown(&stage).contains("line 12"), "folded again");
}
