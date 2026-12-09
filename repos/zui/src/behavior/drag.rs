//! [`Drag`]: a press, a threshold, then moves until the release, with an
//! optional axis lock. Dividers, canvas panning and the overview row.

use crate::event::{Button, Event};
use crate::geom::{Point, Rect};

/// An axis a drag is locked to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    Horizontal,
    Vertical,
}

/// What a drag did.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DragEvent {
    /// It moved by `delta` since the last move, `total` since the press.
    /// The first move is the one that crosses the threshold.
    Moved { delta: Point, total: Point },
    /// It was let go `total` from the press.
    Ended { total: Point },
    /// The press was let go without crossing the threshold: a click.
    Clicked,
}

/// A drag in progress, or waiting for a press.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    threshold: f32,
    axis: Option<Axis>,
    origin: Option<Point>,
    /// Where the last move reported was, past the threshold
    last: Option<Point>,
}

impl Drag {
    /// A drag that starts once the pointer is `threshold` from the press,
    /// moving along `axis` alone when given.
    #[must_use]
    pub const fn new(threshold: f32, axis: Option<Axis>) -> Self {
        Self {
            threshold,
            axis,
            origin: None,
            last: None,
        }
    }

    /// Whether it has crossed the threshold and not been let go.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        self.last.is_some()
    }

    /// Feed it `event`; a press starts it only inside `bounds`.
    pub fn handle(&mut self, event: &Event, bounds: Rect) -> Option<DragEvent> {
        match event {
            Event::PointerDown {
                at,
                button: Button::Primary,
            } if bounds.contains(*at) => {
                self.origin = Some(*at);
                self.last = None;
                None
            }
            Event::PointerMove(at) => self.moved(*at),
            Event::PointerUp {
                at,
                button: Button::Primary,
            } => self.released(*at),
            Event::PointerLeave => {
                self.origin = None;
                self.last = None;
                None
            }
            _ => None,
        }
    }

    fn locked(&self, p: Point) -> Point {
        match self.axis {
            Some(Axis::Horizontal) => Point::new(p.x, 0.0),
            Some(Axis::Vertical) => Point::new(0.0, p.y),
            None => p,
        }
    }

    fn moved(&mut self, at: Point) -> Option<DragEvent> {
        let origin = self.origin?;
        let total = self.locked(at.minus(origin));
        let last = match self.last {
            Some(last) => last,
            None if total.x.hypot(total.y) >= self.threshold => Point::default(),
            None => return None,
        };
        self.last = Some(total);
        Some(DragEvent::Moved {
            delta: total.minus(last),
            total,
        })
    }

    fn released(&mut self, at: Point) -> Option<DragEvent> {
        let origin = self.origin.take()?;
        let was_active = self.last.take().is_some();
        if was_active {
            Some(DragEvent::Ended {
                total: self.locked(at.minus(origin)),
            })
        } else {
            Some(DragEvent::Clicked)
        }
    }
}
