//! Convert a touchscreen contact into a tap or drag in logical points.
use std::time::{Duration, Instant};
use winit::{dpi::LogicalPosition, event::TouchPhase};

type Point = LogicalPosition<f32>;
const SLOP: f32 = 8.;

#[derive(Default)]
pub(super) struct TouchInput {
    contact: Option<Contact>,
    released: Option<(Point, Instant)>,
}

struct Contact {
    id: u64,
    start: Point,
    last: Point,
    dragged: bool,
}

pub(super) enum Gesture {
    Tap,
    Scroll(f32),
}

impl TouchInput {
    pub fn handle(&mut self, id: u64, at: Point, phase: TouchPhase) -> Option<Gesture> {
        if phase == TouchPhase::Started {
            if self.contact.is_none() {
                self.contact = Some(Contact {
                    id,
                    start: at,
                    last: at,
                    dragged: false,
                });
            }
            return None;
        }
        let c = self.contact.as_mut().filter(|c| c.id == id)?;
        let delta = at.y - c.last.y;
        c.dragged |= (at.x - c.start.x).hypot(at.y - c.start.y) > SLOP;
        c.last = at;
        match phase {
            TouchPhase::Moved if c.dragged => Some(Gesture::Scroll(delta)),
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let tap = phase == TouchPhase::Ended && !c.dragged;
                self.contact = None;
                self.released = Some((at, Instant::now()));
                tap.then_some(Gesture::Tap)
            }
            _ => None,
        }
    }

    pub fn synthetic_mouse(&self, at: Point) -> bool {
        self.contact.is_some()
            || self.released.is_some_and(|(p, t)| {
                t.elapsed() < Duration::from_millis(350) && (at.x - p.x).hypot(at.y - p.y) <= SLOP
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tap_is_delivered_once_and_drag_never_taps() {
        let mut input = TouchInput::default();
        let p = Point::new(25., 30.);
        let q = Point::new(25., 54.);
        assert!(input.handle(1, p, TouchPhase::Started).is_none());
        assert!(matches!(
            input.handle(1, p, TouchPhase::Ended),
            Some(Gesture::Tap)
        ));
        assert!(input.synthetic_mouse(p));
        input.handle(2, p, TouchPhase::Started);
        assert!(matches!(
            input.handle(2, q, TouchPhase::Moved),
            Some(Gesture::Scroll(_))
        ));
        assert!(input.handle(2, q, TouchPhase::Ended).is_none());
    }
}
