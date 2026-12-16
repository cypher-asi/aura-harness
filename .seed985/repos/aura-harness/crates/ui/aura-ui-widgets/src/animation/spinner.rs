//! Spinner animation for loading states.

use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

/// Spinner frame sets.
const DOTS_FRAMES: &[&str] = &["◐", "◓", "◑", "◒"];
const BRAILLE_FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];

/// The braille spinner's glyph on frame `frame`.
#[must_use]
pub fn braille_frame(frame: usize) -> char {
    braille_frame_str(frame).chars().next().unwrap_or('⠋')
}

/// The braille spinner's glyph on frame `frame`, as text.
#[must_use]
pub fn braille_frame_str(frame: usize) -> &'static str {
    BRAILLE_FRAMES[frame % BRAILLE_FRAMES.len()]
}

/// How many starting points a spinner can have: one per braille glyph, so
/// spinners of different phases never show the same glyph at once.
pub const SPINNER_PHASES: usize = BRAILLE_FRAMES.len();

/// The marks standing in for a spinner the desktop retouches, one per
/// phase: Unicode noncharacters, which no text holds, where a private-use
/// mark could be a Nerd Font icon. `U+FDD1` and `U+FDD2` are the aura
/// ring's, so phases 1 on start at `U+FDD3`.
pub const HELD_SPINNERS: [char; SPINNER_PHASES] = [
    '\u{FDD0}', '\u{FDD3}', '\u{FDD4}', '\u{FDD5}', '\u{FDD6}', '\u{FDD7}', '\u{FDD8}', '\u{FDD9}',
    '\u{FDDA}', '\u{FDDB}',
];
/// The mark of a spinner at phase 0.
pub const HELD_SPINNER: char = HELD_SPINNERS[0];
/// The two noncharacters standing in for an aura ring's cells.
pub const HELD_AURA: [char; 2] = ['\u{FDD1}', '\u{FDD2}'];

/// The phase of the spinner shown for `key`, such as an agent's id: where
/// in its lap it starts, so a column of busy items doesn't turn in
/// lockstep. A hash of the key, so the same item keeps its phase across
/// redraws, reorders and restarts.
#[must_use]
pub fn spinner_phase(key: &str) -> usize {
    // FNV-1a: a few operations a byte, and the same on every platform.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // The remainder is below `SPINNER_PHASES`, so it fits.
    usize::try_from(hash % SPINNER_PHASES as u64).unwrap_or(0)
}

/// The phase `c` holds a spinner at, when it is a held spinner mark.
#[must_use]
pub fn held_spinner_phase(c: char) -> Option<usize> {
    HELD_SPINNERS.iter().position(|&held| held == c)
}
const WAVE_FRAMES: &[&str] = &[
    "▁", "▂", "▃", "▄", "▅", "▆", "▇", "█", "▇", "▆", "▅", "▄", "▃", "▂",
];
const BOX_FRAMES: &[&str] = &["┤", "┘", "┴", "└", "├", "┌", "┬", "┐"];

/// Spinner animation style.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpinnerStyle {
    /// Circle quarters: ◐ ◓ ◑ ◒
    #[default]
    Dots,
    /// Braille dots pattern
    Braille,
    /// Wave animation
    Wave,
    /// Box rotation
    Box,
}

impl SpinnerStyle {
    /// Get the frames for this style.
    #[must_use]
    const fn frames(self) -> &'static [&'static str] {
        match self {
            Self::Dots => DOTS_FRAMES,
            Self::Braille => BRAILLE_FRAMES,
            Self::Wave => WAVE_FRAMES,
            Self::Box => BOX_FRAMES,
        }
    }
}

/// Animated spinner for loading states.
#[derive(Debug, Clone)]
pub struct Spinner {
    /// Animation style
    style: SpinnerStyle,
    /// Current frame index
    frame_index: usize,
    /// Last update time
    last_update: Instant,
    /// Frame interval
    interval: Duration,
}

impl Spinner {
    /// Create a new spinner with default style.
    #[must_use]
    pub fn new() -> Self {
        Self {
            style: SpinnerStyle::default(),
            frame_index: 0,
            last_update: Instant::now(),
            interval: Duration::from_millis(80),
        }
    }

    /// Create a spinner with a specific style.
    #[must_use]
    pub fn with_style(style: SpinnerStyle) -> Self {
        Self {
            style,
            frame_index: 0,
            last_update: Instant::now(),
            interval: Duration::from_millis(80),
        }
    }

    /// Set the animation interval.
    #[must_use]
    pub const fn with_interval(mut self, interval: Duration) -> Self {
        self.interval = interval;
        self
    }

    /// Get the current frame and advance if needed.
    #[must_use]
    pub fn tick(&mut self) -> &'static str {
        let frames = self.style.frames();
        if self.last_update.elapsed() >= self.interval {
            self.frame_index = (self.frame_index + 1) % frames.len();
            self.last_update = Instant::now();
        }
        frames[self.frame_index]
    }

    /// Get the current frame without advancing.
    #[must_use]
    pub fn current(&self) -> &'static str {
        let frames = self.style.frames();
        frames[self.frame_index]
    }

    /// Reset the spinner to the first frame.
    pub fn reset(&mut self) {
        self.frame_index = 0;
        self.last_update = Instant::now();
    }
}

impl Default for Spinner {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spinner_creation() {
        let spinner = Spinner::new();
        assert_eq!(spinner.current(), "◐");
    }

    #[test]
    fn test_spinner_styles() {
        let styles = [
            SpinnerStyle::Dots,
            SpinnerStyle::Braille,
            SpinnerStyle::Wave,
            SpinnerStyle::Box,
        ];

        for style in styles {
            let mut spinner = Spinner::with_style(style);
            let frame = spinner.tick();
            assert!(!frame.is_empty());
        }
    }

    #[test]
    fn a_key_keeps_its_phase() {
        for key in ["", "aa", "agent-0123456789abcdef", "website"] {
            assert_eq!(spinner_phase(key), spinner_phase(key), "{key:?}");
            assert!(spinner_phase(key) < SPINNER_PHASES);
        }
    }

    #[test]
    fn ids_spread_over_every_phase() {
        let mut seen = [false; SPINNER_PHASES];
        for n in 0..200 {
            seen[spinner_phase(&format!("agent-{n}"))] = true;
        }
        assert!(seen.iter().all(|&s| s), "{seen:?}");
    }

    #[test]
    fn each_phase_has_its_own_mark() {
        for (phase, &mark) in HELD_SPINNERS.iter().enumerate() {
            assert_eq!(held_spinner_phase(mark), Some(phase));
            assert!(!HELD_AURA.contains(&mark));
        }
        assert_eq!(held_spinner_phase(HELD_SPINNER), Some(0));
        assert_eq!(held_spinner_phase('⠋'), None);
    }

    #[test]
    fn test_spinner_reset() {
        let mut spinner = Spinner::new();
        spinner.frame_index = 3;
        spinner.reset();
        assert_eq!(spinner.frame_index, 0);
    }
}
