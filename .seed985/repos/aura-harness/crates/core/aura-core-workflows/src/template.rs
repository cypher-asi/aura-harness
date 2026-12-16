//! Prompt templates: plain text with `{{slot}}`s and no logic.
//!
//! Slots:
//! * `{{ignition}}`: the ignition payload as compact JSON;
//! * `{{ignition.<field>}}`: one top-level field of it (a string as is,
//!   anything else as JSON, an absent field as nothing);
//! * `{{nodes.<node_id>.output}}`: an upstream node's output;
//! * `{{previous.output}}`: the output of the node right before;
//! * `{{run.id}}`, `{{run.started_at}}`, `{{workflow.name}}`.
//!
//! Whitespace inside the braces is ignored. A `{{` with no closing `}}`
//! is text.

use crate::ids::NodeId;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A prompt with slots.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Template(pub String);

/// A slot of a [`Template`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slot {
    Ignition,
    IgnitionField(String),
    NodeOutput(NodeId),
    PreviousOutput,
    RunId,
    RunStartedAt,
    WorkflowName,
}

/// What fills a template's slots.
#[derive(Debug, Clone, Copy)]
pub struct RenderInputs<'a> {
    pub ignition: &'a serde_json::Value,
    /// Outputs of the nodes that finished, by node
    pub outputs: &'a BTreeMap<NodeId, String>,
    /// Output of the node right before, if any
    pub previous: Option<&'a str>,
    pub run_id: &'a str,
    /// RFC 3339
    pub run_started_at: &'a str,
    pub workflow_name: &'a str,
}

/// One piece of a template: text, or a slot as written.
enum Piece<'a> {
    Text(&'a str),
    Slot(&'a str),
}

/// The pieces of `text`, in order.
fn pieces(text: &str) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("{{") {
        let after = &rest[open + 2..];
        let Some(close) = after.find("}}") else {
            break;
        };
        if open > 0 {
            out.push(Piece::Text(&rest[..open]));
        }
        out.push(Piece::Slot(after[..close].trim()));
        rest = &after[close + 2..];
    }
    if !rest.is_empty() {
        out.push(Piece::Text(rest));
    }
    out
}

/// The slot `name` names, or `None` when it names none.
fn slot(name: &str) -> Option<Slot> {
    match name {
        "ignition" => return Some(Slot::Ignition),
        "previous.output" => return Some(Slot::PreviousOutput),
        "run.id" => return Some(Slot::RunId),
        "run.started_at" => return Some(Slot::RunStartedAt),
        "workflow.name" => return Some(Slot::WorkflowName),
        _ => {}
    }
    if let Some(field) = name.strip_prefix("ignition.") {
        return (!field.is_empty()).then(|| Slot::IgnitionField(field.to_string()));
    }
    let node = name.strip_prefix("nodes.")?.strip_suffix(".output")?;
    NodeId::new(node).ok().map(Slot::NodeOutput)
}

impl Template {
    /// Every slot, in order.
    ///
    /// # Errors
    /// The text of the first `{{...}}` that names no slot.
    pub fn slots(&self) -> Result<Vec<Slot>, String> {
        pieces(&self.0)
            .into_iter()
            .filter_map(|piece| match piece {
                Piece::Slot(name) => Some(slot(name).ok_or_else(|| name.to_string())),
                Piece::Text(_) => None,
            })
            .collect()
    }

    /// The prompt, with every slot filled from `inputs`. A slot that names
    /// nothing, or a node with no output yet, is left as written.
    #[must_use]
    pub fn render(&self, inputs: &RenderInputs<'_>) -> String {
        let mut out = String::with_capacity(self.0.len());
        for piece in pieces(&self.0) {
            match piece {
                Piece::Text(text) => out.push_str(text),
                Piece::Slot(name) => match slot(name).and_then(|s| fill(&s, inputs)) {
                    Some(value) => out.push_str(&value),
                    None => {
                        out.push_str("{{");
                        out.push_str(name);
                        out.push_str("}}");
                    }
                },
            }
        }
        out
    }
}

/// What `slot` is filled with, or `None` when `inputs` have nothing for it.
fn fill(slot: &Slot, inputs: &RenderInputs<'_>) -> Option<String> {
    match slot {
        Slot::Ignition => Some(inputs.ignition.to_string()),
        Slot::IgnitionField(field) => Some(match inputs.ignition.get(field) {
            Some(serde_json::Value::String(text)) => text.clone(),
            Some(value) => value.to_string(),
            None => String::new(),
        }),
        Slot::NodeOutput(node) => inputs.outputs.get(node).cloned(),
        Slot::PreviousOutput => Some(inputs.previous.unwrap_or_default().to_string()),
        Slot::RunId => Some(inputs.run_id.to_string()),
        Slot::RunStartedAt => Some(inputs.run_started_at.to_string()),
        Slot::WorkflowName => Some(inputs.workflow_name.to_string()),
    }
}
