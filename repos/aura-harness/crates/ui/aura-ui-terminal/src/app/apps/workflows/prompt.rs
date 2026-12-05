//! What the WORKFLOWS app asks for on the input line: a new workflow's
//! name, a new name, whether to really delete one, or a new value for a
//! setting of the open workflow's selected node.

use super::super::super::{App, AppState};
use super::workflow_id;
use crate::app::workflow::NodeField;
use crate::events::{WorkflowRequest, WorkflowView};
use crate::terminal::KeyResult;
use crossterm::event::{KeyCode, KeyEvent};

/// What the input is asking for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Asking {
    /// A name for a new workflow
    NewName,
    /// A new name for workflow `id`
    Rename { id: String, prompt: String },
    /// Whether to delete workflow `id`
    ConfirmDelete { id: String, prompt: String },
    /// A new value for setting `field` of node `node` of the open workflow
    NodeSetting {
        node: String,
        field: NodeField,
        prompt: String,
    },
}

/// The new workflow's prompt.
const NEW_PROMPT: &str = "New workflow name: ";

impl App {
    /// Ask for a name: a new workflow's, or `row`'s new one.
    pub(super) fn ask_workflow_name(&mut self, row: Option<&WorkflowView>) {
        let asking = match row {
            None => Asking::NewName,
            Some(row) => Asking::Rename {
                id: row.id.clone(),
                prompt: format!("Rename \"{}\" to: ", row.name),
            },
        };
        self.ask_workflow(asking);
        if let Some(row) = row {
            self.input.text.clone_from(&row.name);
            self.input.cursor_pos = self.input.text.len();
        }
    }

    /// Ask whether to delete `row`'s workflow.
    pub(super) fn ask_delete_workflow(&mut self, row: &WorkflowView) {
        let asking = Asking::ConfirmDelete {
            id: row.id.clone(),
            prompt: format!("Delete \"{}\"? y/N ", row.name),
        };
        self.ask_workflow(asking);
    }

    /// Ask for a new value of `field` of node `node`, whose title is
    /// `title`, the input filled with the one it has.
    pub(in crate::app) fn ask_node_setting(
        &mut self,
        node: String,
        field: NodeField,
        (title, value): (&str, String),
    ) {
        let prompt = format!("{} of {title}: ", field.label());
        self.ask_workflow(Asking::NodeSetting {
            node,
            field,
            prompt,
        });
        self.input.cursor_pos = value.len();
        self.input.text = value;
    }

    fn ask_workflow(&mut self, asking: Asking) {
        self.workflows.asking = Some(asking);
        self.input.text.clear();
        self.input.cursor_pos = 0;
        self.chat_state = AppState::WorkflowInput;
    }

    /// A key while the input asks: Enter answers, Esc gives up. A delete
    /// asked about goes on `y` + Enter only.
    pub(in crate::app) fn handle_workflow_input_key(&mut self, key: KeyEvent) -> KeyResult {
        match key.code {
            KeyCode::Esc => {
                self.end_workflow_input();
            }
            KeyCode::Enter => self.submit_workflow_input(),
            _ => {
                self.edit_input(key);
            }
        }
        KeyResult::continue_running()
    }

    fn end_workflow_input(&mut self) -> Option<Asking> {
        self.input.text.clear();
        self.input.cursor_pos = 0;
        self.chat_state = AppState::Idle;
        self.workflows.asking.take()
    }

    fn submit_workflow_input(&mut self) {
        let answer = std::mem::take(&mut self.input.text);
        let answer = answer.trim();
        match self.end_workflow_input() {
            Some(Asking::NewName) if !answer.is_empty() => {
                let name = answer.to_string();
                self.send_workflow_request(WorkflowRequest::Create { name });
            }
            Some(Asking::Rename { id, .. }) if !answer.is_empty() => {
                if let Some(id) = workflow_id(&id) {
                    let name = answer.to_string();
                    let description = None;
                    self.send_workflow_request(WorkflowRequest::Rename {
                        id,
                        name,
                        description,
                    });
                }
            }
            Some(Asking::ConfirmDelete { id, .. }) if is_yes(answer) => {
                if self.workflows.open.as_deref() == Some(id.as_str()) {
                    self.close_workflow_graph();
                }
                if let Some(id) = workflow_id(&id) {
                    self.send_workflow_request(WorkflowRequest::Delete(id));
                }
            }
            Some(Asking::ConfirmDelete { .. }) => self.notify_workflow("Nothing was deleted"),
            Some(Asking::NodeSetting { node, field, .. }) => {
                self.set_node_field(&node, field, answer);
            }
            _ => {}
        }
    }

    /// The input's prompt while it asks.
    #[must_use]
    pub fn workflow_prompt(&self) -> &str {
        match &self.workflows.asking {
            Some(Asking::NewName) => NEW_PROMPT,
            Some(
                Asking::Rename { prompt, .. }
                | Asking::ConfirmDelete { prompt, .. }
                | Asking::NodeSetting { prompt, .. },
            ) => prompt,
            None => "",
        }
    }
}

/// Whether `answer` says yes.
fn is_yes(answer: &str) -> bool {
    answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes")
}
