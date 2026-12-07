//! Model selection is scoped to the hook's caller, never a supplied agent ID.

use crate::error::ToolError;
use crate::tool::{Tool, ToolContext};
use async_trait::async_trait;
use aura_core_types::{ToolDefinition, ToolResult};
use serde_json::{json, Value};

#[derive(Clone, Copy)]
pub(super) enum ModelPickerTool {
    List,
    Select,
}

impl ModelPickerTool {
    fn selection(self, args: &Value) -> Result<Option<&str>, ToolError> {
        if let Some(fields) = args.as_object() {
            match self {
                Self::List if fields.is_empty() => return Ok(None),
                Self::Select if fields.len() == 1 => {
                    if let Some(id) = fields.get("id").and_then(Value::as_str) {
                        return Ok(Some(id));
                    }
                }
                _ => {}
            }
        }
        let expected = match self {
            Self::List => "an empty object",
            Self::Select => "an object containing only a string id",
        };
        Err(ToolError::InvalidArguments(format!(
            "{}: expected {expected}",
            self.name()
        )))
    }
}

#[async_trait]
impl Tool for ModelPickerTool {
    fn name(&self) -> &str {
        match self {
            Self::List => "list_models",
            Self::Select => "select_model",
        }
    }

    fn definition(&self) -> ToolDefinition {
        let (description, properties, required) = match self {
            Self::List => ("List models available to this chat.", json!({}), json!([])),
            Self::Select => (
                "Select a model for this chat's next turn using an id from list_models.",
                json!({"id": {"type": "string"}}),
                json!(["id"]),
            ),
        };
        ToolDefinition::new(
            self.name(),
            description,
            json!({
                "type": "object", "properties": properties, "required": required,
                "additionalProperties": false
            }),
        )
    }

    async fn execute(&self, ctx: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        let id = self.selection(&args)?;
        let name = self.name();
        let Some(hook) = &ctx.agent_control_hook else {
            return Ok(ToolResult::failure(
                name,
                format!("{name}: model picker unavailable in this runtime"),
            ));
        };
        match hook.model_picker(id).await {
            Ok(value) => Ok(ToolResult::success(name, value.to_string())),
            Err(error) => Ok(ToolResult::failure(name, format!("{name}: {error}"))),
        }
    }
}

#[cfg(test)]
mod tests;
