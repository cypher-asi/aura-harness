//! [`Scroll`]: a viewport over longer content. Wheel steps, clamping,
//! scroll-into-view, the scrollbar thumb, and smooth motion on a
//! [`Transition`] when its motion has a duration.

use crate::event::Event;
use crate::geom::Rect;
use crate::motion::{MotionSpec, Transition};
use std::time::Instant;

/// Where a scrollbar's thumb is on its track.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Thumb {
    /// From the track's start
    pub start: f32,
    pub len: f32,
}

/// A vertical scroll position over content.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scroll {
    offset: Transition<f32>,
    viewport: f32,
    content: f32,
}

impl Scroll {
    /// At the top, moving on `spec` (use [`MotionSpec::INSTANT`] to
    /// jump).
    #[must_use]
    pub const fn new(spec: MotionSpec) -> Self {
        Self {
            offset: Transition::settled(0.0, spec),
            viewport: 0.0,
            content: 0.0,
        }
    }

    /// The furthest it scrolls.
    #[must_use]
    pub fn max(&self) -> f32 {
        (self.content - self.viewport).max(0.0)
    }

    /// The offset at `now`.
    #[must_use]
    pub fn offset(&self, now: Instant) -> f32 {
        self.offset.value(now)
    }

    /// Where it is going.
    #[must_use]
    pub fn target(&self) -> f32 {
        self.offset.target()
    }

    /// Whether it is still moving at `now`.
    #[must_use]
    pub fn running(&self, now: Instant) -> bool {
        self.offset.running(now)
    }

    /// Whether it is at the end of the content (or going there).
    #[must_use]
    pub fn at_end(&self) -> bool {
        self.target() >= self.max() - f32::EPSILON
    }

    /// Set the viewport's and the content's lengths; the offset is
    /// clamped to the new range at once.
    pub fn set_extent(&mut self, viewport: f32, content: f32) {
        self.viewport = viewport.max(0.0);
        self.content = content.max(0.0);
        let clamped = self.target().clamp(0.0, self.max());
        if clamped != self.target() {
            self.offset.jump(clamped);
        }
    }

    /// Scroll to `offset`, clamped, from `now`.
    pub fn scroll_to(&mut self, offset: f32, now: Instant) {
        self.offset.retarget(offset.clamp(0.0, self.max()), now);
    }

    /// Scroll by `delta` past where it is going, from `now`.
    pub fn scroll_by(&mut self, delta: f32, now: Instant) {
        self.scroll_to(self.target() + delta, now);
    }

    /// Scroll as little as brings `start..start + len` into view; one
    /// longer than the viewport shows its start.
    pub fn into_view(&mut self, start: f32, len: f32, now: Instant) {
        let top = self.target();
        if start < top || len > self.viewport {
            self.scroll_to(start, now);
        } else if start + len > top + self.viewport {
            self.scroll_to(start + len - self.viewport, now);
        }
    }

    /// Feed it `event`; a wheel over `bounds` scrolls. Whether it moved.
    pub fn handle(&mut self, event: &Event, bounds: Rect, now: Instant) -> bool {
        let Event::Wheel { at, delta } = event else {
            return false;
        };
        if !bounds.contains(*at) {
            return false;
        }
        let before = self.target();
        self.scroll_by(delta.y, now);
        self.target() != before
    }

    /// The thumb on a track `track` long, at least `min` long; `None`
    /// when everything fits.
    #[must_use]
    pub fn thumb(&self, track: f32, min: f32, now: Instant) -> Option<Thumb> {
        if self.content <= self.viewport || self.content <= 0.0 {
            return None;
        }
        let len = (track * self.viewport / self.content).max(min).min(track);
        let max = self.max();
        let along = if max > 0.0 {
            self.offset(now) / max
        } else {
            0.0
        };
        Some(Thumb {
            start: (track - len) * along.clamp(0.0, 1.0),
            len,
        })
    }
}
