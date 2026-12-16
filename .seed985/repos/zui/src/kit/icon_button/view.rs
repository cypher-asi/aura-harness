//! The icon button's decoration of the button's node tree.

use super::style::CLASS;
use crate::component::Justify;
use crate::Node;

/// The button's `node` with the `icon-button` class, its icon centred.
pub(super) fn decorate(node: Node) -> Node {
    node.class(CLASS).justify(Justify::Center)
}
