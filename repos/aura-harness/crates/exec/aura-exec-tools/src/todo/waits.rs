//! What an open todo waits on before anyone can start it: the user
//! ([`TodoItem::needs_user`]), or another item that is still open
//! ([`TodoItem::after`]).

use super::TodoItem;

impl TodoItem {
    /// Whether it is open and waits on the user ([`Self::needs_user`]).
    #[must_use]
    pub fn waits_on_user(&self) -> bool {
        self.status.is_open() && self.needs_user.is_some()
    }
}

/// The item of `todos` that `item` comes after ([`TodoItem::after`]),
/// while that one is open. A missing or closed one holds nothing.
#[must_use]
pub fn waits_for<'a>(todos: &'a [TodoItem], item: &TodoItem) -> Option<&'a TodoItem> {
    let after = item.after.as_deref()?;
    todos
        .iter()
        .find(|other| other.id == after && other.id != item.id && other.status.is_open())
}

/// The open items of `todos` that can be started now: waiting neither on
/// the user nor on another open item.
pub fn startable(todos: &[TodoItem]) -> impl Iterator<Item = &TodoItem> {
    todos.iter().filter(|item| {
        item.status.is_open() && item.needs_user.is_none() && waits_for(todos, item).is_none()
    })
}
