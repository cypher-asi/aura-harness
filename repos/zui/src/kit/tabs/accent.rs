//! A tab strip's accent in tab-index space: tab `i` spans `i..i + 1`,
//! counting the strip's tabs from left to right, however wide each is
//! drawn. At rest the accent covers the shown tab exactly. Showing
//! another sends both its ends together to the new tab on a
//! [`Transition`] of its left edge, on the standard motion, so the old
//! tab drains toward the new one while the new one fills from the side
//! the light comes from: one tab long throughout, never a gap, never two
//! tabs whole.
//!
//! ```text
//! start    [██████████]┊          ┊
//! middle   ┊     [█████┊█████]    ┊
//! end      ┊          ┊[██████████]
//! ```
//!
//! A backend that draws tabs of different widths lights each tab over
//! the share of it the accent covers ([`AccentSpan::cover`]), so the
//! accent moves as the tabs are drawn, cell by cell or pixel by pixel.

use crate::{MotionSpec, Transition};
use std::time::{Duration, Instant};

/// How the accent moves: the theme's standard motion, quick and eased
/// out, so it moves on the first frame after the click and settles
/// softly on the new tab.
pub const ACCENT_MOTION: MotionSpec = MotionSpec::STANDARD;

/// How long a swipe takes, however far apart the tabs are.
pub const ACCENT_SWIPE: Duration = ACCENT_MOTION.duration;

/// Lit shares thinner than this are left dark, so float rounding never
/// lights a sliver of a tab the accent only touches.
const SLIVER: f32 = 1e-4;

/// Where the accent is at a moment, in tab-index space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AccentSpan {
    pub start: f32,
    pub end: f32,
}

/// Tab `index`'s left edge in tab-index space.
#[allow(clippy::cast_precision_loss)] // A strip has a handful of tabs.
const fn edge(index: usize) -> f32 {
    index as f32
}

impl AccentSpan {
    /// The accent resting on tab `index`.
    #[must_use]
    pub const fn on(index: usize) -> Self {
        Self {
            start: edge(index),
            end: edge(index) + 1.0,
        }
    }

    /// The share of tab `index` the accent lights, as `(from, to)` in
    /// `0.0..=1.0` from the tab's left edge; `None` when it lights none.
    #[must_use]
    pub fn cover(self, index: usize) -> Option<(f32, f32)> {
        let left = edge(index);
        let from = self.start.max(left);
        let to = self.end.min(left + 1.0);
        (to - from > SLIVER).then(|| ((from - left).max(0.0), (to - left).min(1.0)))
    }
}

/// A strip's accent: resting on its shown tab, or on its way there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TabsAccent {
    /// The accent's left edge
    slide: Transition<f32>,
    /// The tab it rests on, or swipes to
    to: usize,
}

impl TabsAccent {
    /// The accent resting on tab `index`.
    #[must_use]
    pub const fn rest(index: usize) -> Self {
        Self {
            slide: Transition::settled(edge(index), ACCENT_MOTION),
            to: index,
        }
    }

    /// The tab the accent rests on, or swipes to.
    #[must_use]
    pub const fn target(&self) -> usize {
        self.to
    }

    /// Where the accent is at `now`: on its tab exactly once there.
    #[must_use]
    pub fn span(&self, now: Instant) -> AccentSpan {
        if !self.slide.running(now) {
            return AccentSpan::on(self.to);
        }
        let start = self.slide.value(now);
        AccentSpan {
            start,
            end: start + 1.0,
        }
    }

    /// Whether the accent is still on its way at `now`.
    #[must_use]
    pub fn moving(&self, now: Instant) -> bool {
        self.slide.running(now)
    }

    /// Swipe to tab `index` from wherever the accent is at `now`, so a
    /// switch during a swipe picks the motion up without a jump. Showing
    /// the tab it already goes to changes nothing.
    pub fn retarget(&mut self, index: usize, now: Instant) {
        if index == self.to {
            return;
        }
        self.slide.retarget(edge(index), now);
        self.to = index;
    }

    /// End the swipe: the accent rests on its target.
    pub fn settle(&mut self) {
        self.slide.jump(edge(self.to));
    }
}
