//! Explicit per-run tools, never installed in the ordinary tool catalog.

use super::XyoloGrant;
use crate::error::ToolError;
use crate::fs_tools::{spawn_blocking_tool, FsLsTool, FsReadTool};
use crate::{Tool, ToolContext};
use async_trait::async_trait;
use aura_core_types::{ToolDefinition, ToolResult};
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;

impl XyoloGrant {
    /// Consume the owner's grant to build the complete isolated dispatch table.
    /// Workspace tools use their ordinary sandbox, never an extra root.
    #[must_use]
    pub fn into_isolated_tools(self) -> Vec<Box<dyn Tool>> {
        let grant = Arc::new(self);
        vec![
            Box::new(FsReadTool),
            Box::new(FsLsTool),
            Box::new(Exchange::Read(Arc::clone(&grant))),
            Box::new(Exchange::Create(grant)),
        ]
    }
}

#[derive(Clone)]
enum Exchange {
    Read(Arc<XyoloGrant>),
    Create(Arc<XyoloGrant>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Read {
    name: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    name: String,
    content: String,
}

#[async_trait]
impl Tool for Exchange {
    fn name(&self) -> &str {
        match self {
            Self::Read(_) => "xyolo_read_file",
            Self::Create(_) => "xyolo_create_file",
        }
    }

    fn definition(&self) -> ToolDefinition {
        let mut schema = json!({
            "type": "object",
            "properties": {"name": {"type": "string"}},
            "required": ["name"],
            "additionalProperties": false
        });
        let description = match self {
            Self::Read(_) => "Read one UTF-8 file by basename from the private exchange directory (1 MiB maximum).",
            Self::Create(_) => {
                schema["properties"]["content"] = json!({"type":"string"});
                schema["required"] = json!(["name", "content"]);
                "Create a new UTF-8 file by basename in the private exchange directory (1 MiB maximum). Never overwrites."
            }
        };
        ToolDefinition::new(self.name(), description, schema)
    }

    async fn execute(&self, _: &ToolContext, args: Value) -> Result<ToolResult, ToolError> {
        if matches!(self, Self::Create(_))
            && args
                .get("content")
                .and_then(Value::as_str)
                .is_some_and(|content| content.len() > XyoloGrant::MAX_BYTES)
        {
            return Err(ToolError::InvalidArguments("content exceeds 1 MiB".into()));
        }
        let tool = self.clone();
        spawn_blocking_tool(move || {
            let invalid = |e: serde_json::Error| ToolError::InvalidArguments(e.to_string());
            let text = match &tool {
                Self::Read(grant) => {
                    let Read { name } = serde_json::from_value(args).map_err(invalid)?;
                    String::from_utf8(grant.read_file(&name)?)
                        .map_err(|_| ToolError::InvalidArguments("not UTF-8".into()))?
                }
                Self::Create(grant) => {
                    let Create { name, content } = serde_json::from_value(args).map_err(invalid)?;
                    grant.create_file(&name, content.as_bytes())?;
                    "created".into()
                }
            };
            Ok(ToolResult::success(tool.name(), text))
        })
        .await
    }
}
