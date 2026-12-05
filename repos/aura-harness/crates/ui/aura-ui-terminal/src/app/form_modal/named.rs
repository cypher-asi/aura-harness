//! NEW AGENT and NEW WORKFLOW: a thing made from its name alone.
//!
//! - A permanent agent's name is lowercase letters, digits, `-` and `_`,
//!   not starting with `-` or `_`, up to 40 (the registry's
//!   `validate_name`); letters typed are lowercased. Confirm makes it
//!   ([`UiEvent::CreateDefinition`]) and opens it in the editor.
//! - A workflow's name is any words. Confirm makes a disabled workflow
//!   of that name ([`WorkflowRequest::Create`]).

use super::{CreateForm, FieldText};
use crate::events::{UiEvent, WorkflowRequest};
use zui_kit::ModalField;

/// Longest permanent agent name, in bytes.
const MAX_AGENT_NAME: usize = 40;

/// What the form says under a permanent agent's name it refuses.
pub(crate) const AGENT_NAME_HINT: &str = "a-z, 0-9, - and _ (not first), up to 40";

/// What a name form makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameTarget {
    /// A permanent agent
    Agent,
    /// A workflow
    Workflow,
}

/// A name form's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NameForm {
    target: NameTarget,
    name: FieldText,
}

impl NameForm {
    /// An empty form for a new `target`.
    pub(crate) fn new(target: NameTarget) -> Self {
        Self {
            target,
            name: FieldText::default(),
        }
    }

    /// The name as it is sent.
    fn name(&self) -> String {
        self.name.text.trim().to_string()
    }

    /// What is wrong with the name typed, if anything; nothing while it
    /// is empty.
    fn problem(&self) -> Option<String> {
        let name = self.name();
        let refused =
            self.target == NameTarget::Agent && !name.is_empty() && !is_valid_agent_name(&name);
        refused.then(|| AGENT_NAME_HINT.to_string())
    }
}

/// Whether the registry takes `name` for a permanent agent.
pub(crate) fn is_valid_agent_name(name: &str) -> bool {
    name.len() <= MAX_AGENT_NAME
        && !name.starts_with(['-', '_'])
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

impl CreateForm for NameForm {
    fn title(&self) -> String {
        match self.target {
            NameTarget::Agent => "NEW AGENT",
            NameTarget::Workflow => "NEW WORKFLOW",
        }
        .to_string()
    }

    fn fields(&self) -> Vec<ModalField> {
        let placeholder = match self.target {
            NameTarget::Agent => "reviewer",
            NameTarget::Workflow => "nightly",
        };
        vec![ModalField::text("Name")
            .required()
            .placeholder(placeholder)
            .error(self.problem())]
    }

    fn text(&self, field: usize) -> Option<&FieldText> {
        (field == 0).then_some(&self.name)
    }

    fn text_mut(&mut self, field: usize) -> Option<&mut FieldText> {
        (field == 0).then_some(&mut self.name)
    }

    fn lowercase(&self, _field: usize) -> bool {
        self.target == NameTarget::Agent
    }

    fn submit(&mut self) -> Result<UiEvent, usize> {
        let name = self.name();
        if name.is_empty() || self.problem().is_some() {
            return Err(0);
        }
        Ok(match self.target {
            NameTarget::Agent => UiEvent::CreateDefinition(name),
            NameTarget::Workflow => UiEvent::WorkflowRequest(WorkflowRequest::Create { name }),
        })
    }
}
