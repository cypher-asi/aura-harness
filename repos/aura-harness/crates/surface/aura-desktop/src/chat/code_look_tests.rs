//! How code looks in the native chat: inline code on a box with room
//! above and below it, boxes on adjacent lines kept apart, identifiers
//! with no box, and a fenced block padded as much below as above.

use super::look::Spacing;
use super::tests::{hosted, hosted_at, paint};
use super::*;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use aura_ui_terminal::{App, Message, MessageRole, Theme};

/// The code box's gray, as the chat paints it.
fn surface() -> [u8; 4] {
    let theme = Theme::by_name("cyber");
    ChatColors::of(&theme, Palette::from_theme(&theme)).surface
}

/// A reply of `text` painted in a chat `width` cells wide.
fn painted(text: &str, width: u16) -> Layers {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::Assistant, text));
    if width == 120 {
        hosted(&mut app);
    } else {
        hosted_at(&mut app, (width, 40));
    }
    paint(&app, &mut ChatPainter::default()).0
}

/// The quads in the code box's gray no taller than a code line can be.
fn inline_boxes(out: &Layers) -> Vec<Quad> {
    let line = Spacing::of(&Metrics::new(14.0)).message_line;
    #[allow(clippy::cast_precision_loss)]
    let mut boxes: Vec<Quad> = (out.under.iter())
        .filter(|quad| quad.color == surface() && (quad.h as f32) < line)
        .copied()
        .collect();
    boxes.sort_by_key(|quad| (quad.y, quad.x));
    boxes
}

#[test]
fn inline_code_has_room_above_its_capitals_and_below_its_baseline() {
    let out = painted("Run `gh auth login` first", 120);
    let [code] = inline_boxes(&out)[..] else {
        panic!("one box: {:?}", inline_boxes(&out));
    };
    assert!(code.radius > 0, "rounded: {code:?}");
    let glyphs: Vec<&Quad> = (out.over.iter())
        .filter(|quad| quad.w > 0 && code.x <= quad.x && quad.right() <= code.right())
        .filter(|quad| quad.y < code.bottom() && code.y < quad.bottom())
        .collect();
    assert!(glyphs.len() >= 10, "the code's glyphs: {glyphs:?}");
    for glyph in &glyphs {
        assert!(
            code.y <= glyph.y && glyph.bottom() <= code.bottom(),
            "{glyph:?} in {code:?}"
        );
    }
    let tallest = glyphs.iter().map(|glyph| glyph.y).min().unwrap_or_default();
    let baseline = (glyphs.iter().map(|glyph| glyph.bottom()))
        .min()
        .unwrap_or_default();
    // Four pixels each side; a glyph's bitmap may reach a pixel past
    // its outline for antialiasing.
    assert!(tallest - code.y >= 3, "room above: {code:?} {tallest}");
    assert!(
        code.bottom() - baseline >= 3,
        "room below: {code:?} {baseline}"
    );
}

#[test]
fn boxes_on_adjacent_lines_do_not_touch() {
    let words = ["cargo"; 80].join(" ");
    let out = painted(&format!("Then run `{words}` again."), 60);
    let boxes = inline_boxes(&out);
    assert!(boxes.len() >= 3, "a box a line: {boxes:?}");
    for pair in boxes.windows(2) {
        assert!(
            pair[1].y - pair[0].bottom() >= 1,
            "apart: {:?} {:?}",
            pair[0],
            pair[1]
        );
    }
}

#[test]
fn each_stretch_of_code_has_its_own_box_and_identifiers_none() {
    let out = painted("Edit `a` and `b` in src/lib.rs at 6f1c3aa today.", 120);
    let boxes = inline_boxes(&out);
    assert_eq!(boxes.len(), 2, "{boxes:?}");
    assert_eq!(boxes[0].y, boxes[1].y, "one line");
    assert!(boxes[0].right() < boxes[1].x, "apart: {boxes:?}");
}

#[test]
fn a_code_block_is_padded_as_much_below_its_code_as_above() {
    let out = painted("```rust\nfn main() {}\n```", 120);
    let line = Spacing::of(&Metrics::new(14.0)).line;
    let code_box = (out.under.iter())
        .find(|quad| quad.color == surface() && quad.w > 200)
        .expect("the code box");
    // The language row, the code's row and a row as tall below it.
    #[allow(clippy::cast_precision_loss)]
    let height = code_box.h as f32;
    assert!((height - line * 3.0).abs() <= 1.0, "{code_box:?}");
}
