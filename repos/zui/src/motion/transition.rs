//! [`Transition`]: a value moving from one end to another over a
//! duration on an easing curve, which can be sent somewhere else, or
//! turned round, mid-flight without a jump.

use super::{Lerp, MotionSpec};
use std::time::Instant;

/// A value on its way from `from` to `to`, or settled at `to`. It reads
/// no clock: every call is told the time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transition<T> {
    from: T,
    to: T,
    /// When it started; `None` once settled without having moved.
    started: Option<Instant>,
    spec: MotionSpec,
}

impl<T: Lerp> Transition<T> {
    /// A value at rest at `value`, which moves on `spec` once retargeted.
    #[must_use]
    pub const fn settled(value: T, spec: MotionSpec) -> Self {
        Self {
            from: value,
            to: value,
            started: None,
            spec,
        }
    }

    /// A value moving from `from` to `to`, starting at `now`.
    #[must_use]
    pub const fn new(from: T, to: T, now: Instant, spec: MotionSpec) -> Self {
        Self {
            from,
            to,
            started: Some(now),
            spec,
        }
    }

    /// Where it is going, or is.
    #[must_use]
    pub const fn target(&self) -> T {
        self.to
    }

    /// Where it came from.
    #[must_use]
    pub const fn origin(&self) -> T {
        self.from
    }

    /// The motion it moves on.
    #[must_use]
    pub const fn spec(&self) -> MotionSpec {
        self.spec
    }

    /// How much of its time has passed at `now`, 0 to 1, not eased.
    fn elapsed_fraction(&self, now: Instant) -> f32 {
        let Some(started) = self.started else {
            return 1.0;
        };
        let total = self.spec.duration.as_secs_f32();
        if total <= 0.0 {
            return 1.0;
        }
        (now.saturating_duration_since(started).as_secs_f32() / total).min(1.0)
    }

    /// How far along it is at `now`, 0 to 1, eased.
    #[must_use]
    pub fn progress(&self, now: Instant) -> f32 {
        self.spec.easing.apply(self.elapsed_fraction(now))
    }

    /// The value at `now`.
    #[must_use]
    pub fn value(&self, now: Instant) -> T {
        T::lerp(self.from, self.to, self.progress(now))
    }

    /// Whether it is still moving at `now`.
    #[must_use]
    pub fn running(&self, now: Instant) -> bool {
        self.from != self.to && self.elapsed_fraction(now) < 1.0
    }

    /// Send it to `to` from `now`. Sent back where it came from while it
    /// still moves, it runs the same curve backwards from where it got
    /// to, so it neither jumps nor starts over and is back sooner the
    /// less way it went. Sent anywhere else, it starts from its value at
    /// `now`. Sent where it is going already, nothing changes.
    pub fn retarget(&mut self, to: T, now: Instant) {
        if to == self.to {
            return;
        }
        if self.running(now) && to == self.from {
            *self = self.turned_round(now);
            return;
        }
        *self = Self::new(self.value(now), to, now, self.spec);
    }

    /// The same motion back to `from`, `1 - progress` along at `now`.
    fn turned_round(&self, now: Instant) -> Self {
        let done = self.progress(now);
        let back = self.spec.easing.invert(1.0 - done);
        let elapsed = self.spec.duration.mul_f32(back.clamp(0.0, 1.0));
        Self {
            from: self.to,
            to: self.from,
            started: Some(now.checked_sub(elapsed).unwrap_or(now)),
            spec: self.spec,
        }
    }

    /// Settle it at `value` at once.
    pub fn jump(&mut self, value: T) {
        *self = Self::settled(value, self.spec);
    }
}
