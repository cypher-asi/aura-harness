//! The tooltip's decoration of the popup's node tree.

use super::style::{CARD_VARIANT, CLASS};
use super::TooltipProps;
use crate::Node;

/// The popup's `node` under the `tooltip` class, its card in the
/// `tooltip` variant holding the tooltip's words. A hidden popup has no
/// card, and the words are dropped.
pub(super) fn decorate(props: &TooltipProps, mut node: Node) -> Node {
    for card in &mut node.children {
        card.variants.push(CARD_VARIANT);
    }
    node.class(CLASS).fill_slot([Node::text(&props.text)])
}
