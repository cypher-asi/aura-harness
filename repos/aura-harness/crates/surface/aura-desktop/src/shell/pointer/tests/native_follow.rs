//! The native chat following its end: a message sent comes to the top of
//! the chat, and the reply streams in below it with the view still until
//! it reaches the blank bottom quarter.

use super::native_chat::native;
use super::*;
use crate::chat::hits::ChatHit;
use aura_ui::events::{MessageData, MessageRole};
use aura_ui_terminal::view::chat::{BlockRole, HostedChat};

const NONE: ModifiersState = ModifiersState::empty();

fn view(stage: &Stage) -> &HostedChat {
    stage
        .shell
        .tabs
        .front()
        .tui
        .chat_view()
        .expect("handed over")
}

/// The id of the last block of `role`.
fn last_of(stage: &Stage, role: BlockRole) -> u64 {
    (view(stage).doc.blocks.iter().rev())
        .find(|block| block.role == role)
        .map(|block| block.id)
        .expect("a block of the role")
}

/// [`native`]'s chat with 40 notes under it, scrolled up from its end,
/// then a message typed and sent with Enter.
fn sent_from_scrolled_up() -> Stage {
    let mut stage = native();
    let notes = (0..40).map(|i| {
        UiCommand::ShowMessage(MessageData::new(
            MessageRole::Assistant,
            format!("note {i:02}"),
        ))
    });
    stage.shell.commands(notes);
    stage.draw();
    stage.shell.tabs.front_mut().tui.scroll_up(12);
    stage.draw();
    assert!(!view(&stage).following, "scrolled up");
    stage.type_text("fix the login bug");
    stage.key(NONE, Press::of(NamedKey::Enter));
    stage.draw();
    stage.draw();
    stage
}

#[test]
fn a_sent_message_comes_to_the_top_of_the_chat() {
    let stage = sent_from_scrolled_up();
    assert!(view(&stage).following, "sending follows the end");
    let sent = last_of(&stage, BlockRole::User);
    let chat = stage.shell.painter.chat();
    let (top, _) = chat.body();
    let head = chat.top_of(sent).expect("the sent message shows");
    let cell = stage.shell.metrics.cell;
    assert!(
        head > top && head < top + 2.0 * cell.height,
        "at the top: {head} under {top}"
    );
    let blocks = &view(&stage).doc.blocks;
    let above = blocks[blocks.len() - 2].id;
    assert!(chat.top_of(above).is_none(), "nothing above it shows");
}

#[test]
fn the_reply_streams_below_the_sent_message_until_it_reaches_the_room_below() {
    let mut stage = sent_from_scrolled_up();
    let sent = last_of(&stage, BlockRole::User);
    let head = stage.shell.painter.chat().top_of(sent).unwrap();
    let cell = stage.shell.metrics.cell;
    stage.shell.commands([UiCommand::StartStreaming]);
    let (mut still, mut line) = (false, None::<f32>);
    for i in 0..60 {
        let text = format!("\n\nline {i:02}");
        stage.shell.commands([UiCommand::AppendText(text)]);
        stage.draw();
        let chat = stage.shell.painter.chat();
        let (_, bottom) = chat.body();
        let room = f32::from(view(&stage).room) * cell.height;
        let reply = last_of(&stage, BlockRole::Agent);
        let end = chat.bottom_of(reply).expect("the reply shows");
        assert!(
            end <= bottom - room + 0.5,
            "{end} in the room over {bottom}"
        );
        match chat.top_of(sent) {
            Some(top) if (top - head).abs() < 0.5 => still = true,
            moved => {
                assert!(moved.is_none_or(|top| top < head), "it moves up");
                // Following, the end keeps to the room's top edge.
                let (end, room_line) = end_and_room_line(&stage);
                assert!((end - room_line).abs() < 0.5, "{end} off {room_line}");
                line = Some(end);
            }
        }
    }
    assert!(still, "the view held still while the reply was short");
    assert!(line.is_some(), "the reply outgrew the space above the room");
}

/// Where the reply's end is drawn and where following should keep it:
/// the room's top edge, less the working line a row under the reply.
fn end_and_room_line(stage: &Stage) -> (f32, f32) {
    let chat = stage.shell.painter.chat();
    let (_, bottom) = chat.body();
    let row = stage.shell.metrics.cell.height;
    let room = f32::from(view(stage).room) * row;
    assert!(room > 0.0, "a room is kept");
    let tail = view(stage).tail.len();
    #[allow(clippy::cast_precision_loss)]
    let working = if tail > 0 {
        (tail + 1) as f32 * row
    } else {
        0.0
    };
    let reply = last_of(stage, BlockRole::Agent);
    let end = chat.bottom_of(reply).expect("the reply shows");
    (end, bottom - room - working)
}

#[test]
fn the_room_below_holds_after_resizing_and_clicks_hit_what_is_drawn() {
    let mut stage = sent_from_scrolled_up();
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
        let (end, line) = end_and_room_line(&stage);
        assert!(
            (end - line).abs() < 0.5,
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
