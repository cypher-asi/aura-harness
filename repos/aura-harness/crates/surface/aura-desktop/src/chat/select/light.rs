//! The selection drawn: a shade under the selected text of each block on
//! screen, from the places its glyphs were laid out at.

use super::super::hits::{columns_of, Spot, SpotKind};
use super::Mark;
use crate::scene::{Fill, Quad};
use crate::text::RichLayout;
use crate::zui_paint;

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
        let (x, y) = (spot.text_left(), top + spot.rect[1]);
        // A code line scrolled sideways is shaded inside its box only.
        let (left, right) = spot.text_window().unwrap_or((f32::MIN, f32::MAX));
        let mut shade = |x0: f32, y0: f32, x1: f32, y1: f32| {
            let (x0, x1) = ((x + x0).max(left), (x + x1).min(right));
            out.extend(zui_paint::rgba_quad([x0, y + y0, x1, y + y1], color, 0));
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

/// Recolor in `ink` the glyphs of `over` that sit on one of `shades`,
/// the selection's fills, so selected text reads on the accent. A glyph
/// is on a shade when its centre is; its coverage (alpha) is kept. Color
/// glyphs (emoji, images) keep their own colors.
pub fn ink_selected(over: &mut [Quad], shades: &[Quad], ink: [u8; 4]) {
    ink_toward(over, shades, (ink, 1.0));
}

/// [`ink_selected`] part way: the glyphs on `shades` move from their own
/// color toward `ink` by `amount`, 0 to 1, as a fading jump flash takes
/// them.
pub fn ink_toward(over: &mut [Quad], shades: &[Quad], (ink, amount): ([u8; 4], f32)) {
    let Some(bounds) = shades.iter().map(edges).reduce(|a, b| {
        [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ]
    }) else {
        return;
    };
    let inside =
        |[x0, y0, x1, y1]: [i64; 4], (x, y): (i64, i64)| x0 <= x && x < x1 && y0 <= y && y < y1;
    let amount = amount.clamp(0.0, 1.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let mix = |from: u8, to: u8| {
        let (from, to) = (f32::from(from), f32::from(to));
        (from + (to - from) * amount).round().clamp(0.0, 255.0) as u8
    };
    for glyph in over.iter_mut().filter(|quad| quad.fill == Fill::Mask) {
        let [x0, y0, x1, y1] = edges(glyph);
        let centre = ((x0 + x1) / 2, (y0 + y1) / 2);
        if inside(bounds, centre) && shades.iter().any(|shade| inside(edges(shade), centre)) {
            let [r, g, b, a] = glyph.color;
            glyph.color = [mix(r, ink[0]), mix(g, ink[1]), mix(b, ink[2]), a];
        }
    }
}

/// A quad's left, top, right and bottom pixel edges.
fn edges(quad: &Quad) -> [i64; 4] {
    let (x, y) = (i64::from(quad.x), i64::from(quad.y));
    [x, y, x + i64::from(quad.w), y + i64::from(quad.h)]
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
