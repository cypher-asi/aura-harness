//! Optional fields must survive the provider boundary for every tool.

use super::convert;
use crate::{Message, ModelRequest, ToolDefinition};
use serde_json::json;

#[test]
fn unrelated_tools_keep_optional_fields_and_mutually_exclusive_modes() {
    let tools = vec![
        ToolDefinition::new(
            "run_command",
            "Run",
            json!({
                "type": "object", "properties": {
                    "program": {"type": "string"},
                    "args": {"type": "array", "items": {"type": "string"}},
                    "shell_script": {"type": "string"},
                    "allow_shell": {"type": "boolean"}
                }, "required": []
            }),
        ),
        ToolDefinition::new(
            "assign",
            "Assign",
            json!({
                "type": "object", "properties": {
                    "to": {"type": "string"},
                    "agent": {"type": "string", "enum": ["rust-engineer"]},
                    "placement": {"type": "string", "enum": ["local", "cloud"]},
                    "prompt": {"type": "string"}
                }, "required": ["prompt"]
            }),
        ),
        ToolDefinition::new(
            "queue_status",
            "Queue",
            json!({
                "type": "object", "properties": {
                    "since": {"type": "string"}, "limit": {"type": "integer"}
                }
            }),
        ),
    ];
    let request = ModelRequest::builder("gpt-test", "help")
        .message(Message::user("continue"))
        .tools(tools.clone())
        .try_build()
        .unwrap();

    let body = convert::request_body(&request, super::ResponsesPlan::Chatgpt);

    for (sent, original) in body["tools"].as_array().unwrap().iter().zip(&tools) {
        assert_eq!(
            sent["strict"], false,
            "{} must opt out of strict normalization",
            original.name
        );
        assert_eq!(sent["parameters"], original.input_schema);
    }
}
