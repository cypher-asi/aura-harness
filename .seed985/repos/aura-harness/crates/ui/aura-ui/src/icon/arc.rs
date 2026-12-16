//! SVG's elliptical arcs as cubic curves.
//!
//! An arc in path data is given by its ends, its radii and two flags; it
//! is found on its ellipse as SVG's implementation notes say (F.6.5),
//! then cut into pieces of a quarter turn at most, each drawn as a cubic
//! curve whose control points lie on the ellipse's tangents.

use super::path::Point;
use std::f32::consts::{FRAC_PI_2, PI};

/// An arc as path data gives it.
pub(super) struct Arc {
    pub(super) from: Point,
    pub(super) to: Point,
    pub(super) radii: (f32, f32),
    /// How far the ellipse's x axis is turned, in degrees
    pub(super) rotation: f32,
    /// Whether it takes the long way round
    pub(super) large: bool,
    /// Whether it turns clockwise, as y grows down
    pub(super) sweep: bool,
}

/// An ellipse turned `cos`/`sin` around `center`.
struct Ellipse {
    center: Point,
    rx: f32,
    ry: f32,
    cos: f32,
    sin: f32,
}

impl Ellipse {
    fn at(&self, angle: f32) -> Point {
        let (x, y) = (self.rx * angle.cos(), self.ry * angle.sin());
        Point::new(
            self.center.x + self.cos * x - self.sin * y,
            self.center.y + self.sin * x + self.cos * y,
        )
    }

    /// The tangent at `angle`, as long as the derivative there.
    fn tangent(&self, angle: f32) -> (f32, f32) {
        let (x, y) = (-self.rx * angle.sin(), self.ry * angle.cos());
        (self.cos * x - self.sin * y, self.sin * x + self.cos * y)
    }
}

impl Arc {
    /// The arc as cubic curves, each its two control points and its end;
    /// none when its ends are the same point. `None` when a radius is
    /// zero, where SVG draws a straight line instead.
    pub(super) fn cubics(&self) -> Option<Vec<[Point; 3]>> {
        let (rx, ry) = (self.radii.0.abs(), self.radii.1.abs());
        if rx == 0.0 || ry == 0.0 {
            return None;
        }
        if self.from == self.to {
            return Some(Vec::new());
        }
        let (ellipse, start, turn) = self.on_ellipse(rx, ry);
        // The fewest pieces of a quarter turn or less that make up the
        // whole, which never turns more than once round.
        let count = (1..=4_u8)
            .find(|pieces| f32::from(*pieces) * FRAC_PI_2 >= turn.abs() - 1e-3)
            .unwrap_or(4);
        let step = turn / f32::from(count);
        let reach = 4.0 / 3.0 * (step / 4.0).tan();
        let mut cubics = Vec::with_capacity(usize::from(count));
        let mut angle = start;
        let mut from = self.from;
        for piece in 0..count {
            let next = angle + step;
            let to = if piece + 1 == count {
                self.to
            } else {
                ellipse.at(next)
            };
            let (out_x, out_y) = ellipse.tangent(angle);
            let (in_x, in_y) = ellipse.tangent(next);
            cubics.push([
                Point::new(from.x + reach * out_x, from.y + reach * out_y),
                Point::new(to.x - reach * in_x, to.y - reach * in_y),
                to,
            ]);
            (angle, from) = (next, to);
        }
        Some(cubics)
    }

    /// The ellipse the arc lies on, the angle it starts at and how far
    /// it turns, signed. Radii too short to reach from one end to the
    /// other are scaled up until they just do.
    fn on_ellipse(&self, mut rx: f32, mut ry: f32) -> (Ellipse, f32, f32) {
        let (sin, cos) = self.rotation.to_radians().sin_cos();
        let (hx, hy) = (
            (self.from.x - self.to.x) / 2.0,
            (self.from.y - self.to.y) / 2.0,
        );
        // The half chord in the ellipse's own axes.
        let (x1, y1) = (cos * hx + sin * hy, -sin * hx + cos * hy);
        let short = (x1 * x1) / (rx * rx) + (y1 * y1) / (ry * ry);
        if short > 1.0 {
            rx *= short.sqrt();
            ry *= short.sqrt();
        }
        let (rx2, ry2, x12, y12) = (rx * rx, ry * ry, x1 * x1, y1 * y1);
        let spread = rx2 * y12 + ry2 * x12;
        let mut reach = ((rx2 * ry2 - spread) / spread).max(0.0).sqrt();
        if self.large == self.sweep {
            reach = -reach;
        }
        let (cx1, cy1) = (reach * rx * y1 / ry, -reach * ry * x1 / rx);
        let center = Point::new(
            cos * cx1 - sin * cy1 + (self.from.x + self.to.x) / 2.0,
            sin * cx1 + cos * cy1 + (self.from.y + self.to.y) / 2.0,
        );
        let start_vector = ((x1 - cx1) / rx, (y1 - cy1) / ry);
        let end_vector = ((-x1 - cx1) / rx, (-y1 - cy1) / ry);
        let start = angle((1.0, 0.0), start_vector);
        let mut turn = angle(start_vector, end_vector);
        if self.sweep && turn < 0.0 {
            turn += 2.0 * PI;
        } else if !self.sweep && turn > 0.0 {
            turn -= 2.0 * PI;
        }
        let ellipse = Ellipse {
            center,
            rx,
            ry,
            cos,
            sin,
        };
        (ellipse, start, turn)
    }
}

/// The signed angle from `u` to `v`.
fn angle(u: (f32, f32), v: (f32, f32)) -> f32 {
    (u.0 * v.1 - u.1 * v.0).atan2(u.0 * v.0 + u.1 * v.1)
}
