//! The list row's node tree.

use super::ListRowProps;
use crate::behavior::Interaction;
use crate::component::{CrossAlign, Cursor};
use crate::{Node, State, ViewCx};

/// A row of the icon, the name, the detail and the meta under the
/// `list-row` class: the hit region. The last of the name and the detail
/// takes the room left, so the meta sits at the row's end.
pub(super) fn view(props: &ListRowProps, state: &Interaction, _cx: &ViewCx<'_>) -> Node {
    let mut node = Node::row()
        .key(props.key.clone())
        .class("list-row")
        .states(state.states())
        .state(State::Disabled, props.disabled)
        .align(CrossAlign::Center)
        .hit(Cursor::Pointer);
    if let Some(icon) = props.icon {
        node = node.child(Node::icon(icon).class("list-row-icon"));
    }
    let name = Node::text(props.name.clone()).class("list-row-name");
    node = match &props.detail {
        Some(detail) => node.child(name).child(
            Node::text(detail.clone())
                .class("list-row-detail")
                .fill_width(),
        ),
        None => node.child(name.fill_width()),
    };
    if let Some(meta) = &props.meta {
        node = node.child(Node::text(meta.clone()).class("list-row-meta"));
    }
    node
}
