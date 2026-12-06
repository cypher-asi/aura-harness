//! The to-do a TASKS row stands for, for "Send to channel": whose list
//! holds it, and under which id.

use super::{TaskList, TaskRow};
use crate::events::TodoView;

/// A to-do of an agent's list, as a TASKS row shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ListedTodo {
    /// The agent whose list holds it (hex id)
    pub agent_id: String,
    pub todo: TodoView,
}

impl TaskList {
    /// The to-do row `row` stands for, when its list is known: an item
    /// of a request's list, or a plan's to-do while an agent builds the
    /// plan (the build's list holds the plan's to-dos by their ids).
    pub(crate) fn listed_todo(&self, row: TaskRow) -> Option<ListedTodo> {
        match row {
            TaskRow::Item { task, item, .. } => {
                let todo = self.item(task, item)?.clone();
                let agent_id = self.tasks.get(task)?.agent_id.clone();
                todo.id.as_ref()?;
                Some(ListedTodo { agent_id, todo })
            }
            TaskRow::Todo { plan, todo, .. } => {
                let plan = self.plans.get(plan)?;
                let todo = plan.todos.get(todo)?;
                let id = todo.id.as_deref()?;
                let build = (self.tasks.iter())
                    .find(|task| task.builds && task.plan.as_deref() == Some(plan.path.as_str()))?;
                let listed = (build.items.iter()).find(|item| item.id.as_deref() == Some(id))?;
                Some(ListedTodo {
                    agent_id: build.agent_id.clone(),
                    todo: listed.clone(),
                })
            }
            _ => None,
        }
    }
}
