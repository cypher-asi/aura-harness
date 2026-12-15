//! Code blocks in the native chat stay inside their box: a long line
//! scrolls sideways in it, cut to its text window, with a thumb under
//! the code; a block that fits neither scrolls nor shows one.

use super::super::hits::SpotKind;
use super::super::tests::{hosted_at, paint};
use super::super::*;
use crate::grid::{Metrics, Palette};
use crate::scene::{Layers, Quad};
use aura_ui_terminal::{App, Message, MessageRole, Theme};

/// A command on one line, longer than the chat is wide.
const COMMAND: &str = "cargo test -p aura-desktop --all-features -- --nocapture \
                       --test-threads=1 chat::code::tests::long_lines_stay_inside_the_box";

/// A long command on one line, output laid out in wide columns, and a
/// long web address: each wider than the chat.
fn overflowing() -> [String; 3] {
    let row = |cells: [&str; 6]| cells.map(|cell| format!("{cell:<24}")).concat();
    let table = [
        row([
            "NAME",
            "STATUS",
            "RESTARTS",
            "AGE",
            "NODE",
            "NOMINATED NODE",
        ]),
        row([
            "aura-gateway-7f9c",
            "Running",
            "0",
            "12d",
            "pool-a-1",
            "<none>",
        ]),
    ]
    .join("\n");
    let url = format!("https://example.com/{}?q=1", "segment/".repeat(30));
    [
        format!("```sh\n{COMMAND}\n```"),
        format!("```\n{table}\n```"),
        format!("Open:\n\n```\n{url}\n```"),
    ]
}

/// The theme's colors as the chat paints them.
fn colors() -> ChatColors {
    let theme = Theme::by_name("cyber");
    ChatColors::of(&theme, Palette::from_theme(&theme))
}

/// A reply of `text` in a chat 80 cells wide, painted.
fn reply(text: &str) -> (App, ChatPainter, Layers) {
    let mut app = App::new();
    app.add_message(Message::new(MessageRole::Assistant, text));
    hosted_at(&mut app, (80, 40));
    let mut painter = ChatPainter::default();
    let (out, _) = paint(&app, &mut painter);
    (app, painter, out)
}

/// The code box: the largest quad in the code boxes' gray.
fn code_box(out: &Layers) -> Quad {
    (out.under.iter())
        .filter(|quad| quad.color == colors().surface)
        .max_by_key(|quad| quad.w * quad.h)
        .copied()
        .expect("a code box")
}

/// The glyphs drawn on the box's code rows, under its header row.
fn code_glyphs(out: &Layers, frame: &Quad) -> Vec<Quad> {
    let row = Metrics::new(14.0).cell.height;
    #[allow(clippy::cast_possible_truncation)]
    let rows = frame.y + (row * 1.5) as i32..frame.bottom();
    (out.over.iter())
        .filter(|quad| rows.contains(&(quad.y + quad.h.cast_signed() / 2)))
        .copied()
        .collect()
}

/// Every glyph of the code lies inside the box, at least a column in
/// from its sides.
fn assert_inside(out: &Layers, what: &str) -> Vec<Quad> {
    let frame = code_box(out);
    let column = Metrics::new(14.0).cell.width;
    #[allow(clippy::cast_possible_truncation)]
    let (left, right) = (frame.x + column as i32, frame.right() - column as i32);
    let glyphs = code_glyphs(out, &frame);
    assert!(glyphs.len() > 4, "{what}: the code is drawn");
    for glyph in &glyphs {
        assert!(
            left <= glyph.x && glyph.right() <= right,
            "{what}: {glyph:?} outside the box {frame:?}"
        );
    }
    glyphs
}

/// The code block of `painter`'s first painted block that scrolls.
fn scrolling(painter: &ChatPainter) -> (u64, usize) {
    (painter.painted_spots().into_iter())
        .find_map(|(block, spots)| {
            spots.iter().find_map(|spot| match spot.kind {
                SpotKind::CodeArea { element, .. } => Some((block, element)),
                _ => None,
            })
        })
        .expect("a code block that scrolls")
}

/// The scroll bar's thumb: the box's quads in the line gray, low in it.
fn thumb(out: &Layers) -> Option<Quad> {
    let frame = code_box(out);
    (out.under.iter())
        .find(|quad| quad.color == colors().faint && quad.y > frame.y && quad.h <= 8)
        .copied()
}

#[test]
fn long_lines_stay_inside_the_box() {
    for text in overflowing() {
        let (_, painter, out) = reply(&text);
        assert_inside(&out, &text);
        let (block, element) = scrolling(&painter);
        let target = painter.code_of(block, element).expect("it scrolls");
        assert!(target.overflow > 0.0 && target.scroll == 0.0, "{target:?}");
        let frame = code_box(&out);
        let thumb = thumb(&out).expect("a thumb under the code");
        assert!(
            frame.x < thumb.x && thumb.right() < frame.right() && thumb.bottom() < frame.bottom()
        );
    }
}

#[test]
fn scrolled_to_its_end_a_long_line_shows_its_last_glyphs_inside_the_box() {
    for text in overflowing() {
        let (app, mut painter, out) = reply(&text);
        let before = assert_inside(&out, &text);
        let thumb_before = thumb(&out).expect("a thumb");
        let (block, element) = scrolling(&painter);
        let target = painter.code_of(block, element).expect("it scrolls");
        assert!(painter.scroll_code(&target, f32::MAX));
        let (out, _) = paint(&app, &mut painter);
        let after = assert_inside(&out, &text);
        assert_ne!(before, after, "{text}: the lines moved");
        let moved = painter.code_of(block, element).expect("still scrolls");
        assert_eq!(moved.scroll, moved.overflow, "kept to the end");
        let thumb_after = thumb(&out).expect("a thumb");
        assert!(thumb_after.x > thumb_before.x, "the thumb went right");
        assert_eq!(
            thumb_after.right(),
            thumb_before.right() + thumb_after.x - thumb_before.x
        );
    }
}

#[test]
fn a_block_that_fits_takes_no_wheel_and_shows_no_thumb() {
    let (_, painter, out) = reply("```sh\nls -la\n```");
    assert_inside(&out, "short");
    assert!(thumb(&out).is_none());
    let areas = (painter.painted_spots().into_iter())
        .flat_map(|(_, spots)| spots.iter())
        .filter(|spot| {
            matches!(
                spot.kind,
                SpotKind::CodeArea { .. } | SpotKind::CodeThumb { .. }
            )
        })
        .count();
    assert_eq!(areas, 0);
}

#[test]
fn a_scrolled_line_is_hit_where_its_glyphs_are_drawn() {
    let (app, mut painter, _) = reply(&overflowing()[0]);
    let (block, element) = scrolling(&painter);
    let target = painter.code_of(block, element).expect("it scrolls");
    painter.scroll_code(&target, target.overflow);
    paint(&app, &mut painter);
    let mark = crate::chat::select::Mark {
        block,
        element,
        part: 1,
        byte: "cargo test".len(),
    };
    // Scrolled to its end, the line's start is hidden left of the box.
    let hidden = painter.point_of(mark).expect("laid out");
    let (_, spots) = (painter.painted_spots().into_iter())
        .find(|(id, _)| *id == block)
        .expect("painted");
    let line = (spots.iter())
        .find(|spot| spot.kind.text_part() == Some((element, 1)))
        .expect("the line's spot");
    assert!(
        hidden.x < line.rect[0],
        "{hidden:?} left of {:?}",
        line.rect
    );
    let end = crate::chat::select::Mark {
        byte: COMMAND.len() - "the_box".len(),
        ..mark
    };
    let shown = painter.point_of(end).expect("laid out");
    let hit = painter.hit(shown);
    assert!(
        matches!(hit, Some(hits::ChatHit::Text { part: 1, byte, .. }) if byte == end.byte),
        "{hit:?}"
    );
}
