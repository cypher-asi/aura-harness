//! The menu's node tree.

use super::{MenuItem, MenuProps, MenuState};
use crate::component::{CrossAlign, Cursor, Justify};
use crate::{Node, State, ViewCx};

/// A column of the items under the `menu` class.
pub(super) fn view(props: &MenuProps, state: &MenuState, _cx: &ViewCx<'_>) -> Node {
    Node::column()
        .key(props.key.clone())
        .class("menu")
        .children(
            props
                .items
                .iter()
                .enumerate()
                .map(|(index, item)| row(props, state, index, item)),
        )
}

/// Item `index`: a row of its label, then its shortcut at the far end;
/// selected while highlighted, disabled while it can't be chosen. A hit
/// region with the pointer cursor while enabled.
fn row(props: &MenuProps, state: &MenuState, index: usize, item: &MenuItem) -> Node {
    let states = state
        .items
        .get(index)
        .map(|i| i.states())
        .unwrap_or_default();
    let cursor = if item.disabled {
        Cursor::Default
    } else {
        Cursor::Pointer
    };
    let node = Node::row()
        .key(props.item_key(index))
        .class("menu-item")
        .states(states)
        .state(State::Selected, state.highlighted == Some(index))
        .state(State::Disabled, item.disabled)
        .justify(Justify::SpaceBetween)
        .align(CrossAlign::Center)
        .hit(cursor)
        .child(Node::text(item.label.clone()));
    match &item.shortcut {
        Some(shortcut) => node.child(Node::text(shortcut.clone()).class("menu-shortcut")),
        None => node,
    }
}
