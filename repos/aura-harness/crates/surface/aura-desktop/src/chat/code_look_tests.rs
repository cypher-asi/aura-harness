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
#[allow(clippy::cast_precision_loss)] // Window coordinates at the test's fixed size.
fn code_box_insets_its_header_and_keeps_the_icon_clickable() {
    let metrics = Metrics::new(14.0);
    let line = Spacing::of(&metrics).line;
    for language in ["bash", "rust", ""] {
        let mut app = App::new();
        let reply = format!("Before.\n\n```{language}\necho hi\n```\n\nAfter.");
        app.add_message(Message::new(MessageRole::Assistant, &reply));
        hosted(&mut app);
        let mut painter = ChatPainter::default();
        let (out, _) = paint(&app, &mut painter);
        let frame = out
            .under
            .iter()
            .find(|q| q.color == surface() && q.w > 200)
            .unwrap();
        let top = frame.y as f32;
        let header = top + line;
        let body = header + line;
        let bottom = frame.bottom() as f32;
        assert!((bottom - body - metrics.cell.height - line).abs() <= 1.0);
        let mut label = false;
        let mut icon = false;
        let mut code = false;
        for q in out
            .over
            .iter()
            .filter(|q| frame.y <= q.y && q.bottom() <= frame.bottom())
        {
            assert!(q.y as f32 >= header - 1.0 && q.bottom() as f32 <= bottom - line + 1.0);
            if q.y as f32 >= body - 1.0 {
                code = true;
            } else if q.x < frame.x + 100 {
                label = true;
            } else {
                icon = true;
                let center = crate::geom::Point::new(
                    (q.x + q.right()) as f32 / 2.0,
                    (q.y + q.bottom()) as f32 / 2.0,
                );
                assert!(matches!(
                    painter.hit(center),
                    Some(super::hits::ChatHit::Copy { .. })
                ));
            }
        }
        assert_eq!(label, !language.is_empty(), "{language:?}");
        assert!(icon && code);
    }
}
