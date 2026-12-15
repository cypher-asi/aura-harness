//! Reading and filling a [`Node`] tree: walking it, finding a node by
//! key, and moving an owner's children into a component's slot.

use super::{Key, Node};
use crate::style::State;

/// Every node of a tree, depth first, each before its children
/// ([`Node::walk`]). One stack for the whole walk.
#[derive(Debug, Clone)]
pub struct Walk<'a> {
    stack: Vec<&'a Node>,
}

impl<'a> Iterator for Walk<'a> {
    type Item = &'a Node;

    fn next(&mut self) -> Option<&'a Node> {
        let node = self.stack.pop()?;
        self.stack.extend(node.children.iter().rev());
        Some(node)
    }
}

impl Node {
    /// Every node of the tree, depth first, this one first.
    #[must_use]
    pub fn walk(&self) -> Walk<'_> {
        Walk { stack: vec![self] }
    }

    /// The node keyed `key` in the tree.
    #[must_use]
    pub fn find(&self, key: &Key) -> Option<&Self> {
        self.walk().find(|node| node.key.as_ref() == Some(key))
    }

    /// Whether it has class `class`.
    #[must_use]
    pub fn has_class(&self, class: &str) -> bool {
        self.classes.contains(&class)
    }

    /// Whether it is in `state`.
    #[must_use]
    pub const fn is(&self, state: State) -> bool {
        self.states.contains(state)
    }

    /// `self` with `children` moved into its first slot, depth first
    /// ([`Node::slot`]): how an owner gives a component its children,
    /// with no subtree cloned. A filled slot is no longer one, so the
    /// next fill goes to the next slot. A tree with no slot, such as a
    /// closed fold's, drops `children`.
    #[must_use]
    pub fn fill_slot(mut self, children: impl IntoIterator<Item = Self>) -> Self {
        if let Some(slot) = self.first_slot() {
            slot.slot = false;
            slot.children.extend(children);
        }
        self
    }

    /// Its first slot, depth first.
    fn first_slot(&mut self) -> Option<&mut Self> {
        if self.slot {
            return Some(self);
        }
        self.children.iter_mut().find_map(Self::first_slot)
    }
}
