//! The text input's node tree.

use super::style::{CARET, CLASS, PLACEHOLDER, SELECTION};
use super::{TextInputProps, TextInputState};
use crate::component::{CrossAlign, Cursor};
use crate::{Node, State, ViewCx};

/// A row under the `text-input` class: the text before the selection,
/// the `text-selection`, the text after it, and the `caret` at the
/// caret while focused; with the `placeholder` variant and the
/// placeholder's words while empty.
pub(super) fn view(props: &TextInputProps, state: &TextInputState, _cx: &ViewCx<'_>) -> Node {
    let focused = state.interaction.is_focused() && !props.disabled;
    let row = Node::row()
        .key(&props.key)
        .class(CLASS)
        .variant_if(PLACEHOLDER, state.is_empty())
        .states(state.interaction.states())
        .state(State::Disabled, props.disabled)
        .align(CrossAlign::Center)
        .clip()
        .hit(Cursor::Text);
    let caret = focused.then(|| {
        Node::column()
            .key(props.key.child("caret"))
            .class(CARET)
            .fill_height()
    });
    if state.is_empty() {
        let placeholder = Node::text(props.placeholder.clone()).key(props.key.child("placeholder"));
        return row.children(caret).child(placeholder);
    }
    let (before, selected, after) = state.pieces();
    // The caret sits at the selection's start or its end.
    let caret_first = state
        .selection()
        .is_none_or(|(start, _)| start == state.caret);
    let (caret_before, caret_after) = if caret_first {
        (caret, None)
    } else {
        (None, caret)
    };
    row.child(Node::text(before).key(props.key.child("before")))
        .children(caret_before)
        .child(
            Node::text(selected)
                .key(props.key.child("selection"))
                .class(SELECTION),
        )
        .children(caret_after)
        .child(Node::text(after).key(props.key.child("after")))
}
