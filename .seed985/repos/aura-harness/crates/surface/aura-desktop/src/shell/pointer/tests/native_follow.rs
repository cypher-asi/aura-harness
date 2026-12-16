//! The native chat's scroll bounds, on the real painter: scrolled to the
//! top, the first block sits a gap under the body's top; following the
//! end, the last block (the working line under it, when there is one)
//! ends the runway over the body's bottom, half the body, or higher
//! while the user's latest message heads the view (`native_sent.rs`).

use super::native_chat::native;
use super::*;
use crate::chat::hits::ChatHit;
use aura_ui::events::{MessageData, MessageRole};
use aura_ui_terminal::view::chat::{BlockRole, ChatAction, ChatScrollRequest, HostedChat};

const NONE: ModifiersState = ModifiersState::empty();

/// Within this many pixels counts as on the edge: tops are rounded to
/// whole pixels when painted.
pub(super) const ON: f32 = 0.5;

pub(super) fn view(stage: &Stage) -> &HostedChat {
    stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over")
}

/// The id of the last block of `role`.
pub(super) fn last_of(stage: &Stage, role: BlockRole) -> u64 {
    (view(stage).doc.blocks.iter().rev())
        .find(|block| block.role == role)
        .map(|block| block.id)
        .expect("a block of the role")
}

/// [`native`]'s chat with 40 notes under it, at its end.
pub(super) fn with_notes() -> Stage {
    let mut stage = native();
    let notes = (0..40).map(|i| {
        UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            format!("note {i:02}"),
        ))
    });
    stage.shell.commands(notes);
    stage.draw();
    stage.draw();
    stage
}

/// [`with_notes`] scrolled up from its end, then a message typed and
/// sent with Enter.
pub(super) fn sent_from_scrolled_up() -> Stage {
    let mut stage = with_notes();
    stage.shell.tabs.front_mut().tui.scroll_up(60);
    stage.draw();
    assert!(!view(&stage).following, "scrolled up");
    stage.type_text("fix the login bug");
    stage.key(NONE, Press::of(NamedKey::Enter));
    stage.draw();
    stage.draw();
    stage
}

/// [`sent_from_scrolled_up`], then scrolled to the end as End does.
fn sent_then_at_the_end() -> Stage {
    let mut stage = sent_from_scrolled_up();
    let bottom = ChatAction::Scroll(ChatScrollRequest::Bottom);
    stage.shell.tabs.front_mut().tui.chat_action(bottom);
    stage.draw();
    stage.draw();
    stage
}

/// Whether the topmost block on screen starts on the body's top or, the
/// block above it off the top, at most the gap between two blocks under
/// it.
fn top_filled(stage: &Stage) -> bool {
    let chat = stage.shell.painter.chat();
    let (top, _) = chat.body();
    let first = (view(stage).doc.blocks.iter())
        .find_map(|block| chat.top_of(block.id))
        .expect("a block shows");
    first <= top + stage.shell.metrics.cell.height + ON
}

/// The line the chat's end sits on following it once it has filled the
/// runway: the body's bottom, less the runway, half the body, and the
/// working line a gap under the last block.
pub(super) fn runway_line(stage: &Stage) -> f32 {
    let (top, bottom) = stage.shell.painter.chat().body();
    let row = stage.shell.metrics.cell.height;
    let tail = view(stage).tail.len();
    #[allow(clippy::cast_precision_loss)]
    let working = if tail > 0 {
        (tail + 1) as f32 * row
    } else {
        0.0
    };
    bottom - (bottom - top) / 2.0 - working
}

/// Where the last block is drawn to, and [`runway_line`].
fn end_and_line(stage: &Stage) -> (f32, f32) {
    let chat = stage.shell.painter.chat();
    let last = view(stage).doc.blocks.last().expect("a block").id;
    let end = chat.bottom_of(last).expect("the last block shows");
    (end, runway_line(stage))
}

#[test]
fn scrolled_to_the_top_the_first_block_is_a_gap_under_the_body_top() {
    let mut stage = with_notes();
    stage.shell.tabs.front_mut().tui.scroll_up(10_000);
    stage.draw();
    stage.draw();
    assert!(!view(&stage).following, "scrolled up");
    let chat = stage.shell.painter.chat();
    let (top, _) = chat.body();
    let first = view(&stage).doc.blocks[0].id;
    let at = chat.top_of(first).expect("the first block shows");
    let gap = stage.shell.metrics.cell.height;
    assert!(
        (at - top - gap).abs() < ON,
        "the first block at {at}, the body at {top}"
    );
}

#[test]
fn at_the_end_the_last_block_ends_the_runway_over_the_body_bottom() {
    let stage = with_notes();
    assert!(view(&stage).following, "at the end");
    let (end, line) = end_and_line(&stage);
    assert!(
        (end - line).abs() < ON,
        "the end at {end}, the bottom at {line}"
    );
    assert!(top_filled(&stage), "nothing blank above");
}

#[test]
fn a_short_chat_sits_a_gap_under_the_body_top() {
    let stage = native();
    let chat = stage.shell.painter.chat();
    let (top, bottom) = chat.body();
    let first = view(&stage).doc.blocks[0].id;
    let at = chat.top_of(first).expect("the first block shows");
    let gap = stage.shell.metrics.cell.height;
    assert!(
        (at - top - gap).abs() < ON,
        "the first block at {at}, the body at {top}"
    );
    let (end, _) = end_and_line(&stage);
    assert!(end < bottom - ON, "blank below a short chat's end");
}

#[test]
fn scrolled_to_the_end_a_streaming_reply_fills_the_runway_then_keeps_on_it() {
    let mut stage = sent_then_at_the_end();
    assert!(view(&stage).following, "at the end");
    let (end, line) = end_and_line(&stage);
    assert!(end < line - ON, "the sent message on top, at {end}");
    stage.shell.commands([UiCommand::StartStreaming]);
    let mut reached = false;
    for i in 0..60 {
        let text = format!("\n\nline {i:02}");
        stage.shell.commands([UiCommand::AppendText(text)]);
        stage.draw();
        let (end, line) = end_and_line(&stage);
        assert!(end < line + ON, "line {i:02}: {end} past {line}");
        if reached {
            assert!((end - line).abs() < ON, "line {i:02}: {end} off {line}");
        }
        reached |= (end - line).abs() < ON;
        let reply = last_of(&stage, BlockRole::Agent);
        let chat = stage.shell.painter.chat();
        assert_eq!(chat.bottom_of(reply), Some(end), "the reply is the end");
        assert!(top_filled(&stage), "nothing blank above");
    }
    assert!(reached, "the reply reached the runway");
}

#[test]
fn the_end_holds_after_resizing_and_clicks_hit_what_is_drawn() {
    let mut stage = sent_then_at_the_end();
    let long: Vec<String> = (0..80).map(|i| format!("line {i:02}")).collect();
    let reply = MessageData::new(MessageRole::Assistant, long.join("\n\n"));
    stage.shell.commands([UiCommand::ShowMessage(reply)]);
    stage.draw();
    for (width, height) in [(1400.0, 900.0), (900.0, 560.0), (1200.0, 1000.0)] {
        stage
            .shell
            .resized(crate::geom::Size::new(width, height), 1.0);
        stage.draw();
        stage.draw();
        assert!(view(&stage).following, "still on the end");
        let (end, line) = end_and_line(&stage);
        assert!(
            (end - line).abs() < ON,
            "{end} off {line} at {width}x{height}"
        );
        let reply = last_of(&stage, BlockRole::Agent);
        let words = stage
            .shell
            .painter
            .chat()
            .find(|hit| matches!(hit, ChatHit::Text { block, .. } if *block == reply));
        let at = words.expect("the reply's words are under the pointer somewhere");
        stage.shell.pointer_moved(at);
        assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text);
    }
}
