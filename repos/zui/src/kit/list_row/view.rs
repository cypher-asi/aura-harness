//! The list row's node tree.

use super::style::{CLASS, DETAIL, ICON, META, NAME};
use super::ListRowProps;
use crate::behavior::Interaction;
use crate::component::{CrossAlign, Cursor};
use crate::{Node, State, ViewCx};

/// A row of the icon, the name, the detail and the meta under the
/// `list-row` class: the hit region. The last of the name and the detail
/// takes the room left, so the meta sits at the row's end.
pub(super) fn view(props: &ListRowProps, state: &Interaction, _cx: &ViewCx<'_>) -> Node {
    let mut node = Node::row()
        .key(&props.key)
        .class(CLASS)
        .states(state.states())
        .state(State::Disabled, props.disabled)
        .align(CrossAlign::Center)
        .hit(Cursor::Pointer);
    if let Some(icon) = props.icon {
        node = node.child(Node::icon(icon).class(ICON));
    }
    let name = Node::text(props.name.clone()).class(NAME);
    node = match &props.detail {
        Some(detail) => node
            .child(name)
            .child(Node::text(detail.clone()).class(DETAIL).fill_width()),
        None => node.child(name.fill_width()),
    };
    if let Some(meta) = &props.meta {
        node = node.child(Node::text(meta.clone()).class(META));
    }
    node
}
