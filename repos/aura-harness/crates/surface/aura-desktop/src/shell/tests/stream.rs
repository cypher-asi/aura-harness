//! A reply streaming in is drawn from what the painters kept frame to
//! frame exactly as it would be drawn afresh: the grid's rows and the
//! chat's blocks.

use super::{afresh, stage};
use crate::geom::Size;
use aura_ui::events::UiCommand;
use std::time::Duration;

/// What the painters kept over a streamed reply: the frames that painted
/// fewer pieces of rows anew than the grid has rows, and those whose
/// chat painted only the reply's open end anew.
struct Kept {
    rows: usize,
    blocks: usize,
}

/// Stream a reply with prose, a list and code into a small window, nine
/// characters a frame, asserting each frame is drawn as it would be
/// afresh, chat and all.
fn stream_reply() -> Kept {
    let mut stage = stage();
    // A small window: every frame is rasterized twice.
    stage.shell.resized(Size::new(700.0, 420.0), 1.0);
    stage.seed(true);
    stage.shell.commands([UiCommand::StartStreaming]);
    let reply = "The **kernel** records every step, then `cargo test` runs.\n\n\
                 - one thing that wraps over more than a single line of the chat\n\
                 - another\n\n```rust\nfn main() {}\n```\n\n";
    let text: Vec<char> = reply.repeat(6).chars().collect();
    let mut kept = Kept { rows: 0, blocks: 0 };
    for (i, chunk) in text.chunks(9).enumerate() {
        stage
            .shell
            .commands([UiCommand::AppendText(chunk.iter().collect())]);
        // Spinners turn and the cursor blinks as it streams.
        stage.pass(Duration::from_millis(50));
        let drawn = stage.pixels();
        kept.rows += usize::from(stage.shell.painter.built() < usize::from(stage.shell.rows));
        // The open element, and the ones a chunk settled or started.
        kept.blocks += usize::from(stage.shell.painter.chat().elements_laid() <= 4);
        assert!(
            drawn == afresh(&stage.shell),
            "chunk {i} differs from afresh"
        );
    }
    kept
}

#[test]
fn a_streaming_reply_is_drawn_from_kept_rows_as_it_would_be_afresh() {
    let kept = stream_reply();
    assert!(
        kept.rows > 50,
        "rows were kept from frame to frame: {}",
        kept.rows
    );
}

#[test]
fn the_native_chat_is_drawn_from_kept_blocks_as_it_would_be_afresh() {
    let kept = stream_reply();
    assert!(
        kept.blocks > 50,
        "blocks were kept from frame to frame: {}",
        kept.blocks
    );
}
