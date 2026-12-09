//! The popup's node tree.

use super::style::{CARD, CLASS};
use super::{PopupProps, PopupState};
use crate::component::{CrossAlign, Cursor, Justify};
use crate::{Node, State, ViewCx};

/// A stack under the `popup` class holding, while anything of it shows,
/// the `popup-card` moved to where [`crate::behavior::place`] puts it and
/// faded by its presence; empty while hidden. The card is the slot its
/// owner fills with its content. The stack is laid from the origin its
/// anchor and viewport are measured from.
pub(super) fn view(props: &PopupProps, state: &PopupState, cx: &ViewCx<'_>) -> Node {
    let layer = Node::stack()
        .key(&props.key)
        .class(CLASS)
        .justify(Justify::Start)
        .align(CrossAlign::Start);
    let Some(presence) = state.presence.filter(|p| p.is_visible(cx.now)) else {
        return layer;
    };
    let placed = state.placed(props);
    let card = Node::column()
        .key(props.card_key())
        .class(CARD)
        .hit(Cursor::Default)
        .offset(placed.rect.origin())
        .opacity(presence.visibility(cx.now))
        .slot();
    layer.state(State::Open, presence.is_wanted()).child(card)
}
