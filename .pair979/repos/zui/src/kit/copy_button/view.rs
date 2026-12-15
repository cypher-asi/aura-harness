//! The copy button's decoration of the button's node tree.

use super::style::CLASS;
use crate::motion::Flash;
use crate::{Node, State, ViewCx};

/// The button's `node` with the `copy-button` class, done while `flash`
/// is on at `cx.now`.
pub(super) fn decorate(flash: Option<&Flash>, node: Node, cx: &ViewCx<'_>) -> Node {
    let done = flash.is_some_and(|f| f.is_on(cx.now));
    node.class(CLASS).state(State::Done, done)
}
