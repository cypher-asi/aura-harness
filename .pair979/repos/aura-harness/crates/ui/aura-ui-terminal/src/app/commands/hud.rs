//! What the HUD shows of the agent: mode, usage, todos, jobs, queue,
//! context, instructions and policies.

use crate::app::App;
use crate::components::{Message, MessageRole};
use crate::events::{ContextView, TodoView, UiCommand};

impl App {
    /// Apply a command that updates the HUD; any other comes back.
    pub(super) fn hud_ui_command(&mut self, cmd: UiCommand) -> Option<UiCommand> {
        match cmd {
            UiCommand::SetMode(mode) => self.hud.mode = Some(mode),
            UiCommand::SetApproval(level) => self.hud.approval = Some(level),
            UiCommand::CallStats(call) => self.hud.stats.add(&call),
            UiCommand::Compacted(text) => self.cmd_compacted(&text),
            UiCommand::SetTodos(todos) => self.cmd_set_todos(todos),
            UiCommand::TodoDeleteSteered(id) => {
                if let Some(steered) = self.hud.todo_deletes.get_mut(&id) {
                    *steered = true;
                }
            }
            UiCommand::TodoDeleteFinished(id) => self.finish_todo_delete(&id),
            UiCommand::SetJobs(jobs) => self.hud.jobs = jobs,
            UiCommand::SetQueue(queue) => self.set_queue(queue),
            UiCommand::SetSessionTotals(totals) => self.hud.stats.restore(&totals),
            UiCommand::SetInstructions(files) => self.hud.instructions = Some(files),
            UiCommand::SetPolicies(view) => self.hud.policies = Some(view),
            UiCommand::SetContext(context) => self.cmd_set_context(context),
            other => return Some(other),
        }
        None
    }

    fn cmd_compacted(&mut self, text: &str) {
        self.hud.stats.compactions = self.hud.stats.compactions.saturating_add(1);
        self.add_message(Message::new(MessageRole::System, text));
    }

    fn finish_todo_delete(&mut self, id: &str) {
        if self.hud.todo_deletes.remove(id).is_some() {
            if let Some(todos) = self.hud.unfiltered_todos.take() {
                self.project_todos(todos);
            }
        }
    }

    fn cmd_set_todos(&mut self, todos: Vec<TodoView>) {
        // A steered delete isn't applied until the running turn updates its list.
        // Only an incoming list after the steering acknowledgement can settle it.
        self.hud.todo_deletes.retain(|id, steered| {
            !*steered || todos.iter().any(|todo| todo.id.as_ref() == Some(id))
        });
        self.project_todos(todos);
    }

    pub(in crate::app) fn project_todos(&mut self, mut todos: Vec<TodoView>) {
        let deletes = &self.hud.todo_deletes;
        self.hud.unfiltered_todos = (!deletes.is_empty()).then(|| todos.clone());
        if !deletes.is_empty() {
            todos.retain(|todo| !todo.id.as_ref().is_some_and(|id| deletes.contains_key(id)));
        }
        let agent = self.active_agent_id().to_string();
        self.time_todos(&agent, &todos);
        self.hud.todos = todos;
        self.fit_todo_paging();
        if !self.hud.todos.iter().any(|todo| todo.state.is_closed()) {
            self.set_todo_history_row(None);
        }
        if self.hud.todos.is_empty() {
            self.reset_todo_drawer();
        } else if self.hud.has_open_todos() {
            // Work under way shows the drawer by itself; once it
            // finishes, the drawer hides again until `/todos`.
            self.unforce_todo_drawer();
        }
    }

    fn cmd_set_context(&mut self, context: ContextView) {
        if context.limit_tokens.is_some() {
            self.hud.stats.context_limit = context.limit_tokens;
        }
        self.hud.context = Some(context);
    }
}
