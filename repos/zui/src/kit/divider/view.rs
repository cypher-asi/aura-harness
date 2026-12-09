//! The divider's node tree.

use super::style::CLASS;
use super::{DividerProps, DividerState};
use crate::{Node, State, ViewCx};

/// A box under the `divider` class and its orientation's variant,
/// pressed while dragged: a hit region with the resize cursor. Its
/// thickness comes from style; it stretches along its line.
pub(super) fn view(props: &DividerProps, state: &DividerState, _cx: &ViewCx<'_>) -> Node {
    Node::column()
        .key(&props.key)
        .class(CLASS)
        .variant(props.orientation.variant())
        .state(State::Pressed, state.is_dragging())
        .hit(props.orientation.cursor())
}
