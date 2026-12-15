//! A divider: a rule between two panes, dragged across its line to
//! resize them, on a [`Drag`] locked to that axis. Its look comes from
//! the `divider` rules.

mod style;
mod view;

#[cfg(test)]
mod tests;

pub use style::{rules, CLASS, HORIZONTAL, VERTICAL};

use crate::behavior::{Axis, Drag, DragEvent};
use crate::component::Cursor;
use crate::{Component, Cx, Event, Key, Keyed, Node, ViewCx};

/// How far the pointer goes from the press before a divider moves: any
/// way at all.
const THRESHOLD: f32 = 0.0;

/// Which way a divider's line runs, as a variant of its class.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DividerOrientation {
    /// Top to bottom, between columns; dragged left and right
    #[default]
    Vertical,
    /// Left to right, between rows; dragged up and down
    Horizontal,
}

impl DividerOrientation {
    /// The variant it is styled by.
    #[must_use]
    pub const fn variant(self) -> &'static str {
        match self {
            Self::Vertical => VERTICAL,
            Self::Horizontal => HORIZONTAL,
        }
    }

    /// The axis it is dragged along: across its line.
    #[must_use]
    pub const fn drag_axis(self) -> Axis {
        match self {
            Self::Vertical => Axis::Horizontal,
            Self::Horizontal => Axis::Vertical,
        }
    }

    /// The pointer's look over it.
    #[must_use]
    pub const fn cursor(self) -> Cursor {
        match self {
            Self::Vertical => Cursor::ResizeColumn,
            Self::Horizontal => Cursor::ResizeRow,
        }
    }
}

/// What a divider shows.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DividerProps {
    pub key: Key,
    pub orientation: DividerOrientation,
}

impl DividerProps {
    /// A divider keyed `key` whose line runs `orientation`.
    #[must_use]
    pub fn new(key: impl Into<Key>, orientation: DividerOrientation) -> Self {
        Self {
            key: key.into(),
            orientation,
        }
    }
}

impl Keyed for DividerProps {
    fn key(&self) -> &Key {
        &self.key
    }
}

/// What a divider remembers.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct DividerState {
    /// Its drag; `None` until its first update makes it, locked to the
    /// drag axis of the orientation it has then
    pub drag: Option<Drag>,
}

impl DividerState {
    /// Whether it is being dragged.
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.drag.is_some_and(|drag| drag.is_active())
    }
}

/// What a divider tells its owner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DividerMessage {
    /// It moved by this much along its drag axis since the last move,
    /// positive right or down
    Moved(f32),
    /// The drag ended: let go, or the pointer left the window
    Released,
}

/// The divider component.
pub struct Divider;

impl Component for Divider {
    type Props = DividerProps;
    type State = DividerState;
    type Message = DividerMessage;

    fn update(
        props: &DividerProps,
        state: &mut DividerState,
        event: &Event,
        cx: &Cx<'_>,
    ) -> Option<DividerMessage> {
        let axis = props.orientation.drag_axis();
        let drag = state
            .drag
            .get_or_insert_with(|| Drag::new(THRESHOLD, Some(axis)));
        let was_dragging = drag.is_active();
        match drag.handle(event, cx.bounds) {
            Some(DragEvent::Moved { delta, .. }) => Some(DividerMessage::Moved(match axis {
                Axis::Horizontal => delta.x,
                Axis::Vertical => delta.y,
            })),
            Some(DragEvent::Ended { .. }) => Some(DividerMessage::Released),
            Some(DragEvent::Clicked) => None,
            None => (was_dragging && !drag.is_active()).then_some(DividerMessage::Released),
        }
    }

    fn view(props: &DividerProps, state: &DividerState, cx: &ViewCx<'_>) -> Node {
        view::view(props, state, cx)
    }
}
