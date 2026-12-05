//! [`Lerp`]: how a value goes between two others.

use crate::geom::{unit_to_byte, Color, Point, Rect, Size};

/// A value that can be part way between two others.
pub trait Lerp: Copy + PartialEq {
    /// The value `t` of the way from `from` to `to`; `t` is 0 to 1, or a
    /// little past either end for a curve that overshoots.
    #[must_use]
    fn lerp(from: Self, to: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    fn lerp(from: Self, to: Self, t: f32) -> Self {
        from + (to - from) * t
    }
}

impl Lerp for Point {
    fn lerp(from: Self, to: Self, t: f32) -> Self {
        Self::new(f32::lerp(from.x, to.x, t), f32::lerp(from.y, to.y, t))
    }
}

impl Lerp for Size {
    fn lerp(from: Self, to: Self, t: f32) -> Self {
        Self::new(f32::lerp(from.w, to.w, t), f32::lerp(from.h, to.h, t))
    }
}

impl Lerp for Rect {
    fn lerp(from: Self, to: Self, t: f32) -> Self {
        Self::at(
            Point::lerp(from.origin(), to.origin(), t),
            Size::lerp(from.size(), to.size(), t),
        )
    }
}

impl Lerp for Color {
    fn lerp(from: Self, to: Self, t: f32) -> Self {
        let channel = |a: u8, b: u8| unit_to_byte(f32::lerp(f32::from(a), f32::from(b), t) / 255.0);
        Self::rgba(
            channel(from.r, to.r),
            channel(from.g, to.g),
            channel(from.b, to.b),
            channel(from.a, to.a),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_go_between_their_ends() {
        assert!((f32::lerp(2.0, 4.0, 0.5) - 3.0).abs() < 1e-6);
        assert_eq!(
            Rect::lerp(
                Rect::new(0.0, 0.0, 2.0, 2.0),
                Rect::new(2.0, 2.0, 4.0, 4.0),
                0.5
            ),
            Rect::new(1.0, 1.0, 3.0, 3.0)
        );
        assert_eq!(
            Color::lerp(Color::rgb(0, 0, 0), Color::rgb(255, 255, 255), 0.5),
            Color::rgb(128, 128, 128)
        );
    }
}
