//! EDIT TO-DO: a new text for an item of an agent's to-do list, opened
//! from the to-do drawer's right-click menu (`context_menu/dock.rs`).
//! Save sends it ([`UiEvent::EditTodo`]); an empty text is refused.

use super::{CreateForm, FieldText};
use crate::events::{TodoChange, TodoEdit, UiEvent};
use zui::kit::ModalField;

/// The edit form's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TodoForm {
    /// Agent whose list it is (hex id)
    agent_id: String,
    /// The item's id on that list
    todo_id: String,
    text: FieldText,
}

impl TodoForm {
    /// The form on to-do `todo_id` of `agent_id`'s list, reading `content`.
    pub(crate) fn new(agent_id: String, todo_id: String, content: &str) -> Self {
        Self {
            agent_id,
            todo_id,
            text: FieldText::at_end(content),
        }
    }
}

impl CreateForm for TodoForm {
    fn title(&self) -> String {
        "EDIT TO-DO".to_string()
    }

    fn confirm_label(&self) -> &'static str {
        "Save"
    }

    fn fields(&self) -> Vec<ModalField> {
        vec![ModalField::text("To-do").required()]
    }

    fn text(&self, field: usize) -> Option<&FieldText> {
        (field == 0).then_some(&self.text)
    }

    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        (field == 0).then_some(&mut self.text)
    }

    fn submit(&mut self) -> Result<UiEvent, usize> {
        let text = self.text.text.trim();
        if text.is_empty() {
            return Err(0);
        }
        Ok(UiEvent::EditTodo(TodoEdit {
            agent_id: self.agent_id.clone(),
            todo_id: self.todo_id.clone(),
            change: TodoChange::Content(text.to_string()),
        }))
    }
}
