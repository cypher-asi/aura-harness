//! The list heading's node tree.

use super::{ListHeadingProps, ListHeadingState};
use crate::component::{CrossAlign, Cursor};
use crate::kit::icon_button::IconButton;
use crate::{Component, Node, State, ViewCx};

/// A row of the chevron, the label, the count, then the action at the
/// end, under the `list-heading` class: a hit region, open while open,
/// when it is foldable.
pub(super) fn view(props: &ListHeadingProps, state: &ListHeadingState, cx: &ViewCx<'_>) -> Node {
    let mut node = Node::row()
        .key(props.key.clone())
        .class("list-heading")
        .states(state.heading.states())
        .state(State::Open, props.foldable && props.open)
        .align(CrossAlign::Center);
    if props.foldable {
        node = node.hit(Cursor::Pointer).child(chevron(props.open));
    }
    node = node.child(Node::text(props.label.clone()).class("list-heading-label"));
    if let Some(count) = &props.count {
        node = node.child(Node::text(count.clone()).class("list-heading-count"));
    }
    if let Some(action) = props.action_props() {
        node = node
            .child(Node::spacer())
            .child(IconButton::view(&action, &state.action, cx));
    }
    node
}

/// The fold chevron: open or closed.
fn chevron(open: bool) -> Node {
    let icon = if open { "fold-open" } else { "fold-closed" };
    Node::icon(icon).class("list-heading-chevron")
}
