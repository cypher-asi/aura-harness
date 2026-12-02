//! Spinner, aura and shimmer quads moved to a new animation frame where
//! they are, so a step between ticks changes only these quads and leaves
//! the grid as it was painted.

use crate::geom::Rectangle;
use crate::scene::{GlyphKind, Motion, Quad};
use crate::shapes;
use crate::text::Atlas;
use aura_ui_terminal::animation::{aura_ring, braille_frame, shimmer_rgba};

/// Move every tagged quad in `quads` to animation frame `frame`.
pub(super) fn apply(quads: &mut [Quad], atlas: &mut Atlas, frame: usize) {
    for quad in quads {
        match quad.motion {
            Motion::Still => {}
            Motion::Shimmer {
                index,
                len,
                base,
                hi,
            } => {
                quad.color = shimmer_rgba(frame, usize::from(index), usize::from(len), base, hi);
            }
            Motion::Glyph { .. } => restamp(quad, atlas, frame),
        }
    }
}

/// Replace `quad` with this frame's stamp of its cell, keeping the motion
/// and any slide clip.
fn restamp(quad: &mut Quad, atlas: &mut Atlas, frame: usize) {
    let Motion::Glyph {
        kind,
        cell,
        color,
        clip,
    } = quad.motion
    else {
        return;
    };
    let motion = quad.motion;
    let mut drawn = Vec::new();
    let ch = glyph_char(kind, frame);
    let at = drawn_in(kind, cell.rect());
    if !shapes::draw(&mut drawn, atlas, ch, at, color) || drawn.is_empty() {
        quad.w = 0;
        quad.h = 0;
        quad.motion = motion;
        return;
    }
    *quad = drawn[0];
    quad.motion = motion;
    let Some((top, bottom)) = clip else {
        return;
    };
    match quad.clipped(top, bottom) {
        Some(cut) => {
            *quad = cut;
            quad.motion = motion;
        }
        None => {
            quad.w = 0;
            quad.h = 0;
            quad.motion = motion;
        }
    }
}

/// Where `kind` is drawn for its cell `cell`. Braille's four rows of dots
/// are a quarter of the cell apart and the spinner turns through the top
/// three, so it is drawn an eighth of the cell lower: its middle row on
/// the middle of the line, where the text beside it is centred.
fn drawn_in(kind: GlyphKind, cell: Rectangle) -> Rectangle {
    match kind {
        GlyphKind::Spinner => Rectangle {
            y: cell.y + cell.height / 8.0,
            ..cell
        },
        GlyphKind::Aura(_) => cell,
    }
}

/// The character `kind` shows on `frame`.
fn glyph_char(kind: GlyphKind, frame: usize) -> char {
    match kind {
        GlyphKind::Spinner => braille_frame(frame),
        GlyphKind::Aura(slot) => aura_ring(frame)
            .0
            .chars()
            .nth(usize::from(slot))
            .unwrap_or('\u{2800}'),
    }
}
