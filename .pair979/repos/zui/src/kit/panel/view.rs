//! The panel's node tree.

use super::style::{BODY, CLASS, HEADER, TITLE};
use super::{ActionState, PanelProps, PanelState};
use crate::component::CrossAlign;
use crate::kit::icon_button::IconButton;
use crate::{Component, Node, ViewCx};

/// A column of the header, then the body box, under the `panel` class.
/// The body box is the slot its owner fills.
pub(super) fn view(props: &PanelProps, state: &PanelState, cx: &ViewCx<'_>) -> Node {
    Node::column()
        .key(&props.key)
        .class(CLASS)
        .child(header(props, state, cx))
        .child(
            Node::column()
                .key(props.body_key())
                .class(BODY)
                .fill_height()
                .slot(),
        )
}

/// A row of the title, taking the room left, then the action buttons.
fn header(props: &PanelProps, state: &PanelState, cx: &ViewCx<'_>) -> Node {
    let rest = ActionState::default();
    let actions = props.actions.iter().enumerate().map(|(index, icon)| {
        let action = state.actions.get(index).unwrap_or(&rest);
        IconButton::view(&props.action_props(index, icon), action, cx)
    });
    Node::row()
        .key(props.header_key())
        .class(HEADER)
        .align(CrossAlign::Center)
        .child(Node::text(props.title.clone()).class(TITLE).fill_width())
        .children(actions)
}
