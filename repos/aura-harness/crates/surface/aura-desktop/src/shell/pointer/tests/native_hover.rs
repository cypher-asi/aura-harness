//! Pointer moves over the chat the window draws ask for a frame only
//! when what is lit under the pointer changes, not for each character
//! of plain text it crosses.

use super::native_chat::{native, spot};
use super::*;
use crate::chat::hits::ChatHit;

/// Draw until nothing is left to draw, so a move's frame shows alone.
fn settle(stage: &mut Stage) {
    for _ in 0..8 {
        stage.draw();
        if !stage.shell.dirty() {
            return;
        }
    }
    panic!("the chat keeps asking for frames with nothing moving");
}

/// Two points on the same text that the pointer reaches at different
/// characters.
fn two_places_in_text(stage: &Stage) -> (Point, Point) {
    let first = spot(stage, |hit| matches!(hit, ChatHit::Text { .. }));
    let Some(ChatHit::Text {
        block,
        element,
        part,
        byte,
    }) = stage.shell.painter.chat().hit(first)
    else {
        panic!("text under {first:?}");
    };
    let other = spot(stage, |hit| {
        matches!(
            *hit,
            ChatHit::Text { block: b, element: e, part: p, byte: at }
                if (b, e, p) == (block, element, part) && at != byte
        )
    });
    (first, other)
}

#[test]
fn plain_text_under_a_moving_pointer_asks_for_no_frame() {
    let mut stage = native();
    let (first, other) = two_places_in_text(&stage);
    stage.shell.pointer_moved(first);
    settle(&mut stage);

    stage.shell.pointer_moved(other);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text);
    assert!(
        !stage.shell.dirty(),
        "a move across text changes nothing drawn"
    );
}

#[test]
fn a_link_or_copy_button_under_the_pointer_asks_for_a_frame() {
    let mut stage = native();
    let (text, _) = two_places_in_text(&stage);
    let link = spot(&stage, |hit| matches!(hit, ChatHit::Link { .. }));
    let copy = spot(&stage, |hit| matches!(hit, ChatHit::Copy { .. }));
    stage.shell.pointer_moved(text);
    settle(&mut stage);

    stage.shell.pointer_moved(link);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    assert!(stage.shell.dirty(), "the link lights");
    settle(&mut stage);
    stage.shell.pointer_moved(link);
    assert!(!stage.shell.dirty(), "still on the link: nothing new");

    stage.shell.pointer_moved(text);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Text);
    assert!(stage.shell.dirty(), "the link goes out");
    settle(&mut stage);

    stage.shell.pointer_moved(copy);
    assert_eq!(stage.shell.cursor_icon(), CursorIcon::Pointer);
    assert!(stage.shell.dirty(), "the copy button lights");
}
