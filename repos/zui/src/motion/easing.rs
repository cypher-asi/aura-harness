//! Easing curves: how far along a motion is for how far along its time
//! is, both 0 to 1, and back.

/// An easing curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Easing {
    /// Even speed throughout
    Linear,
    /// Quick at first, settling into place: `1 - (1 - t)^3`. The standard
    /// curve every fold, slide and zoom moves on.
    #[default]
    CubicOut,
    /// Slow at first, then quick: `t^3`.
    CubicIn,
    /// Slow at both ends.
    CubicInOut,
}

impl Easing {
    /// How far along the motion is at `t` of its time, both 0 to 1;
    /// `t` outside is clamped.
    #[must_use]
    pub fn apply(self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Self::Linear => t,
            Self::CubicOut => 1.0 - (1.0 - t).powi(3),
            Self::CubicIn => t.powi(3),
            Self::CubicInOut => {
                if t < 0.5 {
                    4.0 * t.powi(3)
                } else {
                    1.0 - (-2.0 * t + 2.0).powi(3) / 2.0
                }
            }
        }
    }

    /// The time, 0 to 1, at which the motion is `y` along: the inverse of
    /// [`Self::apply`], so a motion turned round mid-flight can carry on
    /// from where it got to.
    #[must_use]
    pub fn invert(self, y: f32) -> f32 {
        let y = y.clamp(0.0, 1.0);
        match self {
            Self::Linear => y,
            Self::CubicOut => 1.0 - (1.0 - y).cbrt(),
            Self::CubicIn => y.cbrt(),
            Self::CubicInOut => {
                if y < 0.5 {
                    (y / 4.0).cbrt()
                } else {
                    1.0 - (2.0 * (1.0 - y)).cbrt() / 2.0
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Easing;

    const ALL: [Easing; 4] = [
        Easing::Linear,
        Easing::CubicOut,
        Easing::CubicIn,
        Easing::CubicInOut,
    ];

    #[test]
    fn every_curve_starts_at_zero_and_ends_at_one() {
        for easing in ALL {
            assert!(easing.apply(0.0).abs() < 1e-6, "{easing:?}");
            assert!((easing.apply(1.0) - 1.0).abs() < 1e-6, "{easing:?}");
            assert!((easing.apply(2.0) - 1.0).abs() < 1e-6, "{easing:?}");
        }
    }

    #[test]
    fn invert_undoes_apply() {
        for easing in ALL {
            for step in 0..=20_u8 {
                let t = f32::from(step) / 20.0;
                let back = easing.invert(easing.apply(t));
                assert!((back - t).abs() < 1e-3, "{easing:?} at {t}: {back}");
            }
        }
    }

    #[test]
    fn cubic_out_is_the_fold_curve() {
        // aura_ui::design::fold_progress at half its time.
        assert!((Easing::CubicOut.apply(0.5) - 0.875).abs() < 1e-6);
    }
}
