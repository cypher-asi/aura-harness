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
        GlyphKind::Spinner(_) => Rectangle {
            y: cell.y + cell.height / 8.0,
            ..cell
        },
        GlyphKind::Aura(_) => cell,
    }
}

/// The character `kind` shows on `frame`. A spinner is its phase ahead of
/// the shared frame, so it turns at the same pace from its own start.
fn glyph_char(kind: GlyphKind, frame: usize) -> char {
    match kind {
        GlyphKind::Spinner(phase) => braille_frame(frame.wrapping_add(usize::from(phase))),
        GlyphKind::Aura(slot) => aura_ring(frame)
            .chars()
            .nth(usize::from(slot))
            .unwrap_or('\u{2800}'),
    }
}

#[cfg(test)]
mod tests {
    use super::glyph_char;
    use crate::scene::GlyphKind;
    use aura_ui_terminal::animation::{braille_frame, SPINNER_PHASES};

    #[test]
    fn spinners_of_different_phases_show_different_glyphs_at_once() {
        let frame = 41;
        let glyphs: Vec<char> = (0..SPINNER_PHASES)
            .map(|phase| glyph_char(GlyphKind::Spinner(u8::try_from(phase).unwrap()), frame))
            .collect();
        for (a, ga) in glyphs.iter().enumerate() {
            for (b, gb) in glyphs.iter().enumerate().skip(a + 1) {
                assert_ne!(ga, gb, "phases {a} and {b} on frame {frame}");
            }
        }
    }

    #[test]
    fn a_phase_shows_the_same_glyph_for_the_same_frame() {
        for frame in [0, 7, 1_000] {
            let kind = GlyphKind::Spinner(4);
            assert_eq!(glyph_char(kind, frame), glyph_char(kind, frame));
            assert_eq!(glyph_char(kind, frame), braille_frame(frame + 4));
        }
        assert_eq!(
            glyph_char(GlyphKind::Spinner(0), 3),
            braille_frame(3),
            "phase 0 is the shared spinner"
        );
    }
}
