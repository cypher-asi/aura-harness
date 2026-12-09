//! The collapsible's node tree.

use super::{CollapsibleProps, CollapsibleState};
use crate::component::{CrossAlign, Cursor};
use crate::{Node, State, ViewCx};

/// A column of the header, then the body while it shows, under the
/// `collapsible` class, open while open or opening.
pub(super) fn view(props: &CollapsibleProps, state: &CollapsibleState, cx: &ViewCx<'_>) -> Node {
    let open = state.is_open(props.open);
    let node = Node::column()
        .key(props.key.clone())
        .class("collapsible")
        .state(State::Open, open)
        .child(header(props, state, open));
    match body(props, state, cx) {
        Some(body) => node.child(body),
        None => node,
    }
}

/// A row of the fold icon, then the title: the hit region.
fn header(props: &CollapsibleProps, state: &CollapsibleState, open: bool) -> Node {
    let icon = if open { "fold-open" } else { "fold-closed" };
    Node::row()
        .key(props.header_key())
        .class("collapsible-header")
        .states(state.header.states())
        .align(CrossAlign::Center)
        .hit(Cursor::Pointer)
        .child(Node::icon(icon))
        .child(Node::text(props.title.clone()))
}

/// The body in its box: revealed by the fold's fraction while it folds,
/// whole while open and settled, left out while closed and settled.
fn body(props: &CollapsibleProps, state: &CollapsibleState, cx: &ViewCx<'_>) -> Option<Node> {
    let shown = Node::column()
        .key(props.body_key())
        .class("collapsible-body")
        .child(props.body.clone());
    match state.fold {
        Some(fold) if fold.running(cx.now) => Some(shown.reveal(fold.fraction(cx.now))),
        Some(fold) => fold.is_open().then_some(shown),
        None => props.open.then_some(shown),
    }
}
