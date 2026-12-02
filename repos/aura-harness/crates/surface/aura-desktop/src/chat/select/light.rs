//! The selection drawn: a shade under the selected text of each block on
//! screen, from the places its glyphs were laid out at.

use super::super::hits::{columns_of, Spot, SpotKind};
use super::Mark;
use crate::scene::Quad;
use crate::text::RichLayout;

/// The selected bytes of a spot's text, and whether the selection goes
/// on past it.
struct Stretch {
    from: usize,
    to: usize,
    on: bool,
}

/// Shade into `out` what of `spots`, painted in block `block` with its
/// top at `top`, lies between `first` and `last`; `order` compares a
/// block's place with theirs (less, equal or greater than each).
pub fn light(
    spots: &[Spot],
    (block, top): (u64, f32),
    (first, last): (Mark, Mark),
    order: (std::cmp::Ordering, std::cmp::Ordering),
    (color, out): ([u8; 4], &mut Vec<Quad>),
) {
    use std::cmp::Ordering::{Greater, Less};
    if order.0 == Less || order.1 == Greater {
        return;
    }
    for spot in spots {
        let Some((element, part)) = spot.kind.text_part() else {
            continue;
        };
        let key = (element, part);
        let starts = block == first.block && key == (first.element, first.part);
        let ends = block == last.block && key == (last.element, last.part);
        if (block == first.block && key < (first.element, first.part))
            || (block == last.block && key > (last.element, last.part))
        {
            continue;
        }
        let stretch = Stretch {
            from: if starts { first.byte } else { 0 },
            to: if ends {
                last.byte
            } else {
                spot.kind.text_len()
            },
            on: !ends,
        };
        let (x, y) = (spot.rect[0], top + spot.rect[1]);
        let mut shade = |x0: f32, y0: f32, x1: f32, y1: f32| {
            out.extend(Quad::solid(x + x0, y + y0, x + x1, y + y1, color));
        };
        match &spot.kind {
            SpotKind::Text { layout, .. } => lines(layout, &stretch, &mut shade),
            SpotKind::Cells { text, cell, .. } => {
                let column = |byte: usize| {
                    let byte = super::text::clamp(text, byte);
                    columns_of(&text[..byte]) * cell
                };
                let x1 = column(stretch.to) + if stretch.on { cell / 2.0 } else { 0.0 };
                if x1 > column(stretch.from) {
                    shade(column(stretch.from), 0.0, x1, spot.rect[3] - spot.rect[1]);
                }
            }
            _ => {}
        }
    }
}

/// Each line of `layout` the stretch covers, as `shade` takes it.
fn lines(layout: &RichLayout, stretch: &Stretch, shade: &mut impl FnMut(f32, f32, f32, f32)) {
    let (first, x0) = layout.caret(stretch.from);
    let (last, x1) = layout.caret(stretch.to.max(stretch.from));
    // A selection going on past the text shows the line break it takes.
    let tail = if stretch.on { layout.height / 4.0 } else { 0.0 };
    for (index, line) in layout.lines.iter().enumerate().take(last + 1).skip(first) {
        let left = if index == first { x0 } else { 0.0 };
        let right = if index == last { x1 + tail } else { line.width };
        if right > left {
            shade(left, line.top, right, line.top + line.height);
        }
    }
}
