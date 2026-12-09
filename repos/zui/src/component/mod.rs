//! The component model: [`Component`] (logic and presentation, apart),
//! [`Node`] (what a view returns) and [`Specialize`] (a component made
//! from another without copying it).

mod node;
mod run;
mod specialize;

pub use node::{Animated, Content, CrossAlign, Cursor, Direction, Justify, Key, Node, Sizing};
pub use run::{Marks, Run};
pub use specialize::{Extended, Specialize, Specialized};

use crate::event::Event;
use crate::geom::Rect;
use crate::motion::MotionSpec;
use crate::style::{Theme, Token};
use crate::Frame;
use std::time::{Duration, Instant};

/// What an update is told besides the event.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cx<'a> {
    /// The time; nothing in zui reads a clock
    pub now: Instant,
    /// Where the component was laid out in the last frame
    /// ([`crate::Frame::bounds`])
    pub bounds: Rect,
    /// The theme, for the durations and easings motions take
    pub theme: &'a Theme,
    /// The last frame, where a composite finds its children's bounds
    /// ([`Self::child`]); `None` before the first
    pub frame: Option<&'a Frame>,
}

impl<'a> Cx<'a> {
    /// At `now`, laid out at `bounds`, under `theme`, with no frame.
    #[must_use]
    pub const fn new(now: Instant, bounds: Rect, theme: &'a Theme) -> Self {
        Self {
            now,
            bounds,
            theme,
            frame: None,
        }
    }

    /// `self` with the last frame `frame`.
    #[must_use]
    pub const fn with_frame(mut self, frame: &'a Frame) -> Self {
        self.frame = Some(frame);
        self
    }

    /// At the bounds the node keyed `key` had in the last frame, as its
    /// parent forwards an event to it; empty bounds, which no point is
    /// inside, without a frame or a node of that key.
    #[must_use]
    pub fn child(&self, key: &Key) -> Self {
        let bounds = self.frame.map(|f| f.bounds(key)).unwrap_or_default();
        self.at(bounds)
    }

    /// The theme's standard motion.
    #[must_use]
    pub fn motion(&self) -> MotionSpec {
        MotionSpec::standard(self.theme)
    }

    /// The theme's duration `token`; `fallback` when it has none.
    #[must_use]
    pub fn duration(&self, token: Token, fallback: Duration) -> Duration {
        self.theme.token(token).unwrap_or(fallback)
    }

    /// The same time, for a child laid out at `bounds`.
    #[must_use]
    pub const fn at(self, bounds: Rect) -> Self {
        Self { bounds, ..self }
    }
}

/// What a view is told.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewCx<'a> {
    /// The time, for animated values
    pub now: Instant,
    /// The theme; a view reads no look from it, only motion timings
    pub theme: &'a Theme,
}

impl<'a> ViewCx<'a> {
    /// At `now`, under `theme`.
    #[must_use]
    pub const fn new(now: Instant, theme: &'a Theme) -> Self {
        Self { now, theme }
    }
}

/// A component: its logic ([`Component::update`]) and its presentation
/// ([`Component::view`]), kept apart. Its look comes from the theme's
/// rules for the classes its view names. It is a type, not an object:
/// its state lives wherever the app keeps it.
pub trait Component {
    /// What its owner gives it
    type Props;
    /// What it remembers between events
    type State: Default;
    /// What it tells its owner
    type Message;

    /// Handle `event`, laid out and timed as `cx` says; what to tell the
    /// owner, if anything. Pure: no clock, no renderer.
    fn update(
        props: &Self::Props,
        state: &mut Self::State,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<Self::Message>;

    /// The node tree showing `props` and `state` at `cx.now`.
    fn view(props: &Self::Props, state: &Self::State, cx: &ViewCx<'_>) -> Node;
}
