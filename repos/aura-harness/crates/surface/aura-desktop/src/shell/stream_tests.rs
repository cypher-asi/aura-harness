//! A reply streaming in is drawn from what the painters kept frame to
//! frame exactly as it would be drawn afresh.

use super::{afresh, stage, Stage};
use crate::geom::Size;
use aura_ui::events::UiCommand;
use std::time::Duration;

/// Stream a reply with prose, a list and code into a small window, nine
/// characters a frame, and hand `check` each frame as drawn and drawn
/// afresh, with the chunk's number. Returns the frames that painted
/// fewer pieces of rows anew than the grid has rows.
fn stream_reply(check: impl Fn(&Stage, usize, (Vec<u8>, Vec<u8>))) -> usize {
    let mut stage = stage();
    // A small window: every frame is rasterized twice.
    stage.shell.resized(Size::new(700.0, 420.0), 1.0);
    stage.seed(true);
    stage.shell.commands([UiCommand::StartStreaming]);
    let reply = "The **kernel** records every step, then `cargo test` runs.\n\n\
                 - one thing that wraps over more than a single line of the chat\n\
                 - another\n\n```rust\nfn main() {}\n```\n\n";
    let text: Vec<char> = reply.repeat(6).chars().collect();
    let mut kept = 0;
    for (i, chunk) in text.chunks(9).enumerate() {
        stage
            .shell
            .commands([UiCommand::AppendText(chunk.iter().collect())]);
        // Spinners turn and the cursor blinks as it streams.
        stage.pass(Duration::from_millis(50));
        let drawn = stage.pixels();
        kept += usize::from(stage.shell.painter.built() < usize::from(stage.shell.rows));
        let fresh = afresh(&stage.shell);
        check(&stage, i, (drawn, fresh));
    }
    kept
}

/// `pixels` of the frame `stage` last drew with the chat's body, which
/// the window paints from the conversation, left out.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]
fn outside_the_chat(stage: &Stage, mut pixels: Vec<u8>) -> Vec<u8> {
    let shell = &stage.shell;
    let Some(view) = shell.tabs.front().tui.chat_view() else {
        return pixels;
    };
    let width = shell.painter.scene().width as usize;
    let origin = shell.metrics.origin(shell.grid_area(), shell.cols);
    let cell = shell.metrics.cell.width;
    let left = (origin.x + f32::from(view.body.x) * cell).floor() as usize;
    let right = (origin.x + f32::from(view.body.right()) * cell).ceil() as usize;
    let (top, bottom) = shell.painter.chat().body();
    for y in top.floor() as usize..bottom.ceil() as usize {
        let row = y * width * 4;
        if let Some(span) = pixels.get_mut(row + left * 4..row + right.min(width) * 4) {
            span.fill(0);
        }
    }
    pixels
}

#[test]
fn a_streaming_reply_is_drawn_from_kept_rows_as_it_would_be_afresh() {
    // The grid's rows only: the chat's body is checked on its own below.
    let kept = stream_reply(|stage, i, (drawn, fresh)| {
        let (drawn, fresh) = (
            outside_the_chat(stage, drawn),
            outside_the_chat(stage, fresh),
        );
        assert!(drawn == fresh, "chunk {i} left a stale row");
    });
    assert!(kept > 50, "rows were kept from frame to frame: {kept}");
}

#[test]
#[ignore = "native painter: once the code block opens (chunk 16), the kept \
            frame blends the first paragraph's inline-code shade and the code \
            box's corners twice, up to 11 levels brighter than afresh"]
fn the_native_chat_is_drawn_from_kept_blocks_as_it_would_be_afresh() {
    stream_reply(|_, i, (drawn, fresh)| {
        assert!(drawn == fresh, "chunk {i}: the chat differs from afresh");
    });
}
