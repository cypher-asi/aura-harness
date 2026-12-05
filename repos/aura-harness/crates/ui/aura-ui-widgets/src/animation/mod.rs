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
    braille_frame, braille_frame_str, held_spinner_phase, spinner_phase, Spinner, SpinnerStyle,
    HELD_AURA, HELD_SPINNER, HELD_SPINNERS, SPINNER_PHASES,
};

/// The cell the desktop draws in place of a spinner at phase 0, then
/// retouches.
pub const HELD_SPINNER_MARK: &str = HELD_SPINNER_MARKS[0];
/// The cell the desktop draws in place of a spinner at each phase
/// ([`HELD_SPINNERS`], as text).
pub const HELD_SPINNER_MARKS: [&str; SPINNER_PHASES] = [
    "\u{FDD0}", "\u{FDD3}", "\u{FDD4}", "\u{FDD5}", "\u{FDD6}", "\u{FDD7}", "\u{FDD8}", "\u{FDD9}",
    "\u{FDDA}", "\u{FDDB}",
];
/// The two cells the desktop draws in place of an aura ring.
pub const HELD_AURA_MARK: &str = "\u{FDD1}\u{FDD2}";

/// The mark of a spinner at `phase`, wrapped to the phases there are.
#[must_use]
pub fn held_spinner_mark(phase: usize) -> &'static str {
    HELD_SPINNER_MARKS[phase % SPINNER_PHASES]
}

/// Whether `c` is a mark the desktop retouches: a spinner at any phase or
/// a cell of an aura ring.
#[must_use]
pub fn is_held(c: char) -> bool {
    held_spinner_phase(c).is_some() || HELD_AURA.contains(&c)
}

/// `text` read off a screen drawn with held glyphs, each mark put back as
/// the glyph it stands for on frame `frame`.
#[must_use]
pub fn unhold(text: String, frame: usize) -> String {
    if !text.contains(is_held) {
        return text;
    }
    let ring = aura_ring(frame);
    let ring: Vec<char> = ring.chars().collect();
    text.chars()
        .map(|c| match held_spinner_phase(c) {
            Some(phase) => braille_frame(frame.wrapping_add(phase)),
            None if c == HELD_AURA[0] => ring[0],
            None if c == HELD_AURA[1] => ring[1],
            None => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::text::Span;

    #[test]
    fn a_mark_takes_the_cell_of_the_glyph_it_stands_for() {
        for mark in HELD_SPINNER_MARKS {
            assert_eq!(Span::raw(mark).width(), 1, "{mark:?}");
        }
        assert_eq!(Span::raw(HELD_AURA_MARK).width(), AURA_WIDTH);
    }

    #[test]
    fn each_mark_is_its_phases_char() {
        for (phase, mark) in HELD_SPINNER_MARKS.iter().enumerate() {
            assert_eq!(mark.chars().collect::<Vec<_>>(), [HELD_SPINNERS[phase]]);
            assert_eq!(held_spinner_mark(phase), *mark);
            assert!(mark.chars().all(is_held));
        }
        assert_eq!(held_spinner_mark(SPINNER_PHASES + 2), HELD_SPINNER_MARKS[2]);
        assert!(HELD_AURA_MARK.chars().all(is_held));
        assert!(!is_held('⠋'));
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

    #[test]
    fn a_phased_mark_is_copied_as_its_phases_glyph() {
        let frame = 7;
        let shown = format!("{} busy", held_spinner_mark(3));
        assert_eq!(
            unhold(shown, frame),
            format!("{} busy", braille_frame(frame + 3))
        );
    }
}
