//! [`Focus`]: which component of a group takes keys, in a focus order
//! that Tab and Shift+Tab walk, wrapping at the ends.

use crate::component::Key;
use crate::event::{Event, KeyCode};

/// A focus order and the component in it that has focus.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Focus {
    order: Vec<Key>,
    current: Option<usize>,
}

impl Focus {
    /// Nothing focused, in `order`.
    #[must_use]
    pub fn new(order: Vec<Key>) -> Self {
        Self {
            order,
            current: None,
        }
    }

    /// The focused component's key.
    #[must_use]
    pub fn current(&self) -> Option<&Key> {
        self.current.and_then(|i| self.order.get(i))
    }

    /// Whether `key` has focus.
    #[must_use]
    pub fn is_focused(&self, key: &Key) -> bool {
        self.current() == Some(key)
    }

    /// Focus `key`; whether it is in the order.
    pub fn set(&mut self, key: &Key) -> bool {
        let found = self.order.iter().position(|k| k == key);
        if found.is_some() {
            self.current = found;
        }
        found.is_some()
    }

    /// Focus nothing.
    pub fn clear(&mut self) {
        self.current = None;
    }

    /// Focus the next one, the first after the last or from nothing.
    pub fn next(&mut self) {
        let len = self.order.len();
        if len > 0 {
            self.current = Some(self.current.map_or(0, |i| (i + 1) % len));
        }
    }

    /// Focus the one before, the last before the first or from nothing.
    pub fn previous(&mut self) {
        let len = self.order.len();
        if len > 0 {
            self.current = Some(self.current.map_or(len - 1, |i| (i + len - 1) % len));
        }
    }

    /// Feed it `event`: Tab moves on, Shift+Tab back. Whether it moved.
    pub fn handle(&mut self, event: &Event) -> bool {
        let Event::Key(key) = event else {
            return false;
        };
        if key.code != KeyCode::Tab || key.modifiers.ctrl || key.modifiers.alt {
            return false;
        }
        if key.modifiers.shift {
            self.previous();
        } else {
            self.next();
        }
        true
    }
}
