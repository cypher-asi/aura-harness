//! The motion model: easing curves, [`Lerp`], [`Transition`] and the
//! motions built on it ([`Presence`], [`Expand`], [`Flash`]). Everything
//! in zui that moves, moves on these, with its duration and easing read
//! from the theme's tokens ([`MotionSpec::from_theme`]).

mod easing;
mod kinds;
mod lerp;
mod transition;

pub use easing::Easing;
pub use kinds::{Expand, Flash, Phase, Presence};
pub use lerp::Lerp;
pub use transition::Transition;

use crate::style::{token, Theme, Token};
use std::time::Duration;

/// How a motion moves: how long it takes and on which curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MotionSpec {
    pub duration: Duration,
    pub easing: Easing,
}

impl MotionSpec {
    /// The standard motion when no theme says otherwise: 150 ms, cubic
    /// ease-out, the fold's.
    pub const STANDARD: Self = Self::new(Duration::from_millis(150), Easing::CubicOut);

    /// No motion: a change shows at once.
    pub const INSTANT: Self = Self::new(Duration::ZERO, Easing::Linear);

    /// `duration` on `easing`.
    #[must_use]
    pub const fn new(duration: Duration, easing: Easing) -> Self {
        Self { duration, easing }
    }

    /// The motion `theme`'s tokens `duration` and `easing` name; each
    /// missing one is the standard motion's.
    #[must_use]
    pub fn from_theme(theme: &Theme, duration: Token, easing: Token) -> Self {
        Self {
            duration: theme.token(duration).unwrap_or(Self::STANDARD.duration),
            easing: theme.token(easing).unwrap_or(Self::STANDARD.easing),
        }
    }

    /// The theme's standard motion: [`token::DURATION_FOLD`] on
    /// [`token::EASING_STANDARD`].
    #[must_use]
    pub fn standard(theme: &Theme) -> Self {
        Self::from_theme(theme, token::DURATION_FOLD, token::EASING_STANDARD)
    }
}
