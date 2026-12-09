//! The button's node tree.

use super::ButtonProps;
use crate::behavior::Interaction;
use crate::component::{CrossAlign, Cursor};
use crate::{Node, State, ViewCx};

/// A row of the icon, then the label, under the `button` class.
pub(super) fn view(props: &ButtonProps, state: &Interaction, _cx: &ViewCx<'_>) -> Node {
    let mut node = Node::row()
        .key(props.key.clone())
        .class("button")
        .variant(props.size.variant())
        .variant_if("icon", props.label.is_none())
        .states(state.states())
        .state(State::Disabled, props.disabled)
        .state(State::Selected, props.selected)
        .align(CrossAlign::Center)
        .hit(Cursor::Pointer);
    for variant in &props.variants {
        node = node.variant(variant);
    }
    if let Some(icon) = props.icon {
        node = node.child(Node::icon(icon).class("button-icon"));
    }
    if let Some(label) = &props.label {
        node = node.child(Node::text(label.clone()).class("button-label"));
    }
    node
}
