//! The panel's node tree.

use super::{ActionState, PanelProps, PanelState};
use crate::component::CrossAlign;
use crate::kit::icon_button::IconButton;
use crate::{Component, Node, ViewCx};

/// A column of the header, then the body, under the `panel` class.
pub(super) fn view(props: &PanelProps, state: &PanelState, cx: &ViewCx<'_>) -> Node {
    Node::column()
        .key(props.key.clone())
        .class("panel")
        .child(header(props, state, cx))
        .child(
            Node::column()
                .key(props.body_key())
                .class("panel-body")
                .fill_height()
                .child(props.body.clone()),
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
        .class("panel-header")
        .align(CrossAlign::Center)
        .child(
            Node::text(props.title.clone())
                .class("panel-title")
                .fill_width(),
        )
        .children(actions)
}
