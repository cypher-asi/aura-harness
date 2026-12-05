//! Counting presses in a row, for double and triple clicks. The time and
//! place of each press are handed in, so a front end counts in its own
//! units (cells, pixels) and tests use fixed instants.

use std::time::{Duration, Instant};

/// Presses closer together than this count as one more in a row.
pub const DOUBLE_CLICK: Duration = Duration::from_millis(400);

/// The presses in a row so far: one, two (a double click) or three.
#[derive(Debug, Clone, Copy, Default)]
pub struct ClickCounter {
    /// The last press: when, where and how many in a row it made
    last: Option<(Instant, (f32, f32), u8)>,
}

impl ClickCounter {
    /// A press at `at` at `now`: how many presses in a row it makes. It
    /// counts on from the last press when that came within
    /// [`DOUBLE_CLICK`] and `slop` of it either way, and after three it
    /// starts over at one.
    pub fn press(&mut self, now: Instant, at: (f32, f32), slop: f32) -> u8 {
        let count = match self.last {
            Some((when, from, count))
                if now.saturating_duration_since(when) <= DOUBLE_CLICK
                    && (from.0 - at.0).abs() <= slop
                    && (from.1 - at.1).abs() <= slop =>
            {
                count % 3 + 1
            }
            _ => 1,
        };
        self.last = Some((now, at, count));
        count
    }

    /// Forget the last press, so the next one counts from one.
    pub fn reset(&mut self) {
        self.last = None;
    }
}
