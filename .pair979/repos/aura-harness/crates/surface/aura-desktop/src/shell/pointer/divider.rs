//! Dragging a divider between panels on zui's kit [`Divider`]: its drag
//! is locked across the divider's line, and each move it reports moves
//! the divider's edge by as much, which the chrome turns into the panes'
//! splits (`chrome::Chrome::drag`).

use crate::chrome::Divider as Band;
use crate::geom::Point;
use std::time::Instant;
use zui::event::Button;
use zui::kit::{Divider, DividerMessage, DividerOrientation, DividerProps, DividerState};
use zui::{Component, Cx, Event};

/// A divider being dragged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct DividerDrag {
    /// Which divider
    pub band: Band,
    state: DividerState,
    /// Where its edge is, on the grid's part of the window
    edge: Point,
}

/// Which way `band`'s line runs.
const fn orientation(band: Band) -> DividerOrientation {
    match band {
        Band::Agents | Band::Right => DividerOrientation::Vertical,
        Band::Records => DividerOrientation::Horizontal,
    }
}

fn zui_point(at: Point) -> zui::Point {
    zui::Point::new(at.x, at.y)
}

impl DividerDrag {
    /// A drag of `band` pressed at `at`.
    pub(super) fn start(band: Band, at: Point) -> Self {
        let mut drag = Self {
            band,
            state: DividerState::default(),
            edge: at,
        };
        let press = Event::PointerDown {
            at: zui_point(at),
            button: Button::Primary,
        };
        drag.feed(&press, at);
        drag
    }

    /// Feed the divider `event`, laid out over `at`.
    fn feed(&mut self, event: &Event, at: Point) -> Option<DividerMessage> {
        let props = DividerProps::new("divider", orientation(self.band));
        let theme = zui::Theme::default();
        let bounds = zui::Rect::new(at.x - 1.0, at.y - 1.0, 2.0, 2.0);
        let cx = Cx::new(Instant::now(), bounds, &theme);
        Divider::update(&props, &mut self.state, event, &cx)
    }

    /// The pointer moved to `to`: where the edge is now.
    pub(super) fn moved(&mut self, to: Point) -> Point {
        let message = self.feed(&Event::PointerMove(zui_point(to)), to);
        if let Some(DividerMessage::Moved(by)) = message {
            match orientation(self.band) {
                DividerOrientation::Vertical => self.edge.x += by,
                DividerOrientation::Horizontal => self.edge.y += by,
            }
        }
        self.edge
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_divider_follows_the_pointer_across_its_line_alone() {
        let mut drag = DividerDrag::start(Band::Agents, Point::new(100.0, 40.0));
        let edge = drag.moved(Point::new(130.0, 90.0));
        assert_eq!((edge.x, edge.y), (130.0, 40.0));
        let mut drag = DividerDrag::start(Band::Records, Point::new(100.0, 40.0));
        let edge = drag.moved(Point::new(130.0, 90.0));
        assert_eq!((edge.x, edge.y), (100.0, 90.0));
    }
}
