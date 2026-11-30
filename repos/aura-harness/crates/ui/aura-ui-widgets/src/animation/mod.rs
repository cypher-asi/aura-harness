//! Animation utilities for the terminal.

mod aura;
mod fade;
mod shimmer;
mod spinner;

pub use aura::{aura_ring, AURA_WIDTH};
pub use fade::{fade_area, fade_in};
pub use shimmer::{hold_glyphs, shimmer_pass_frames, shimmer_rgba, shimmer_spans, Hold};
pub(crate) use shimmer::{mix, rgb};
pub use spinner::{
    braille_frame, braille_frame_str, Spinner, SpinnerStyle, HELD_AURA, HELD_SPINNER,
};

/// The cell the desktop draws in place of a spinner, then retouches.
pub const HELD_SPINNER_MARK: &str = "\u{E000}";
/// The two cells the desktop draws in place of an aura ring.
pub const HELD_AURA_MARK: &str = "\u{E001}\u{E002}";
