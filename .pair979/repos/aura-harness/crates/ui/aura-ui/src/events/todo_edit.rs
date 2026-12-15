//! A change the user made by hand to an item of an agent's todo list,
//! from the to-do drawer's right-click menu.

/// What the user changed of one of an agent's todos
/// ([`crate::events::UiEvent::EditTodo`]).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TodoEdit {
    /// Agent whose list it is (hex id)
    pub agent_id: String,
    /// [`crate::events::TodoView::id`] of the item
    pub todo_id: String,
    /// What changed
    pub change: TodoChange,
}

/// How a todo changed by hand.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum TodoChange {
    /// It reads this now
    Content(String),
    /// It was taken off the list
    Delete,
}
