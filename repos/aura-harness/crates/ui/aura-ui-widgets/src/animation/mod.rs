//! Animation utilities for the terminal.

mod aura;
mod fade;
mod shimmer;
mod spinner;
mod swipe;

pub use swipe::{swipe_progress, AccentSpan, TabSwipe, TAB_SWIPE};

pub use aura::{aura_ring, AURA_WIDTH};
pub use fade::{fade_area, fade_color, fade_in};
pub use shimmer::{
    hold_glyphs, shimmer_pass_frames, shimmer_rgba, shimmer_spans, Hold, SHIMMER_MARK,
};
pub(crate) use shimmer::{mix, rgb};
pub use spinner::{
    braille_frame, braille_frame_str, Spinner, SpinnerStyle, HELD_AURA, HELD_SPINNER,
};

/// The cell the desktop draws in place of a spinner, then retouches.
pub const HELD_SPINNER_MARK: &str = "\u{FDD0}";
/// The two cells the desktop draws in place of an aura ring.
pub const HELD_AURA_MARK: &str = "\u{FDD1}\u{FDD2}";

/// `text` read off a screen drawn with held glyphs, each mark put back as
/// the glyph it stands for on frame `frame`.
#[must_use]
pub fn unhold(text: String, frame: usize) -> String {
    let held = |c: char| c == HELD_SPINNER || HELD_AURA.contains(&c);
    if !text.contains(held) {
        return text;
    }
    let ring = aura_ring(frame);
    let ring: Vec<char> = ring.chars().collect();
    text.chars()
        .map(|c| match c {
            HELD_SPINNER => braille_frame(frame),
            c if c == HELD_AURA[0] => ring[0],
            c if c == HELD_AURA[1] => ring[1],
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::text::Span;

    #[test]
    fn a_mark_takes_the_cell_of_the_glyph_it_stands_for() {
        assert_eq!(Span::raw(HELD_SPINNER_MARK).width(), 1);
        assert_eq!(Span::raw(HELD_AURA_MARK).width(), AURA_WIDTH);
    }

    #[test]
    fn copied_text_holds_the_glyphs_not_their_marks() {
        let frame = 7;
        let ring = aura_ring(frame);
        let shown = format!("{HELD_SPINNER_MARK} Thinking… {HELD_AURA_MARK} task");
        assert_eq!(
            unhold(shown, frame),
            format!("{} Thinking… {ring} task", braille_frame(frame))
        );
        assert_eq!(unhold("plain \u{E000}".into(), frame), "plain \u{E000}");
    }
}
