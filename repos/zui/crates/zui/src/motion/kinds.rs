//! [`Presence`], [`Expand`] and [`Flash`]: the motions components use
//! most, each a [`Transition`] or a timing over one.

use super::{MotionSpec, Transition};
use std::time::{Duration, Instant};

/// Where something that comes and goes is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// Gone
    Hidden,
    /// Coming in
    Entering,
    /// In
    Shown,
    /// Going out
    Exiting,
}

/// Something that enters and exits: a popup, a lightbox, an overview.
/// Its visibility goes 0 to 1 on the way in and back on the way out, and
/// turns round from where it got to when shown while exiting or hidden
/// while entering.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Presence {
    motion: Transition<f32>,
}

impl Presence {
    /// Hidden, entering and exiting on `spec`.
    #[must_use]
    pub const fn hidden(spec: MotionSpec) -> Self {
        Self {
            motion: Transition::settled(0.0, spec),
        }
    }

    /// Start entering at `now`.
    pub fn show(&mut self, now: Instant) {
        self.motion.retarget(1.0, now);
    }

    /// Start exiting at `now`.
    pub fn hide(&mut self, now: Instant) {
        self.motion.retarget(0.0, now);
    }

    /// Whether it is shown or entering: where it is going.
    #[must_use]
    pub fn is_wanted(&self) -> bool {
        self.motion.target() > 0.5
    }

    /// How visible it is at `now`, 0 to 1: an opacity or a scale.
    #[must_use]
    pub fn visibility(&self, now: Instant) -> f32 {
        self.motion.value(now)
    }

    /// Its phase at `now`.
    #[must_use]
    pub fn phase(&self, now: Instant) -> Phase {
        match (self.is_wanted(), self.motion.running(now)) {
            (true, true) => Phase::Entering,
            (true, false) => Phase::Shown,
            (false, true) => Phase::Exiting,
            (false, false) => Phase::Hidden,
        }
    }

    /// Whether anything of it shows at `now`.
    #[must_use]
    pub fn is_visible(&self, now: Instant) -> bool {
        self.phase(now) != Phase::Hidden
    }
}

/// A collapsible's fold: open or closed, and how far it shows on its
/// way. Its fraction is the node's reveal and the chevron's turn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Expand {
    motion: Transition<f32>,
}

impl Expand {
    /// Open or closed, folding on `spec`.
    #[must_use]
    pub const fn new(open: bool, spec: MotionSpec) -> Self {
        Self {
            motion: Transition::settled(if open { 1.0 } else { 0.0 }, spec),
        }
    }

    /// Whether it is open or opening.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.motion.target() > 0.5
    }

    /// Open or close it from `now`; mid-fold, it turns round.
    pub fn set_open(&mut self, open: bool, now: Instant) {
        self.motion.retarget(if open { 1.0 } else { 0.0 }, now);
    }

    /// Open it if closed and close it if open, from `now`.
    pub fn toggle(&mut self, now: Instant) {
        self.set_open(!self.is_open(), now);
    }

    /// How much of it shows at `now`, 0 to 1.
    #[must_use]
    pub fn fraction(&self, now: Instant) -> f32 {
        self.motion.value(now)
    }

    /// How much of an extent `full` long shows at `now`.
    #[must_use]
    pub fn extent(&self, full: f32, now: Instant) -> f32 {
        full * self.fraction(now)
    }

    /// Whether it is still folding at `now`.
    #[must_use]
    pub fn running(&self, now: Instant) -> bool {
        self.motion.running(now)
    }
}

/// A flash: whole for `hold`, then fading out over its motion. A copy
/// button's check holds and doesn't fade; a jump's flash holds one fold
/// and fades over another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flash {
    started: Option<Instant>,
    hold: Duration,
    fade: MotionSpec,
}

impl Flash {
    /// A flash that holds for `hold` and then fades on `fade`.
    #[must_use]
    pub const fn new(hold: Duration, fade: MotionSpec) -> Self {
        Self {
            started: None,
            hold,
            fade,
        }
    }

    /// Start it at `now`; a flash already on starts over.
    pub fn fire(&mut self, now: Instant) {
        self.started = Some(now);
    }

    /// How strong it is at `now`, 1 to 0.
    #[must_use]
    pub fn strength(&self, now: Instant) -> f32 {
        let Some(started) = self.started else {
            return 0.0;
        };
        let since = now.saturating_duration_since(started);
        let Some(fading) = since.checked_sub(self.hold) else {
            return 1.0;
        };
        let total = self.fade.duration.as_secs_f32();
        if total <= 0.0 || fading >= self.fade.duration {
            return 0.0;
        }
        1.0 - self.fade.easing.apply(fading.as_secs_f32() / total)
    }

    /// Whether it shows at all at `now`.
    #[must_use]
    pub fn is_on(&self, now: Instant) -> bool {
        self.strength(now) > 0.0
    }
}
