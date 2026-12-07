use super::*;
use crate::catalog::ToolProfile;
use crate::sandbox::Sandbox;
use crate::tool::{AgentControlHook, AgentMessage};
use crate::{ToolCatalog, ToolConfig};
use std::sync::Arc;

struct Picker;

#[async_trait]
impl AgentControlHook for Picker {
    async fn model_picker(&self, id: Option<&str>) -> Result<Value, String> {
        match id {
            Some("unknown") => Err("unknown model".into()),
            _ => Ok(json!({"selection": id})),
        }
    }

    async fn deliver_message(&self, _: AgentMessage<'_>) -> Result<(), String> {
        unreachable!()
    }

    async fn lifecycle(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: &str,
    ) -> Result<(), String> {
        unreachable!()
    }

    async fn delegate_task(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: &str,
        _: Option<&Value>,
        _: Option<&str>,
    ) -> Result<(), String> {
        unreachable!()
    }
}

fn context() -> ToolContext {
    ToolContext::new(
        Sandbox::new(&std::env::temp_dir()).unwrap(),
        ToolConfig::default(),
    )
}

#[tokio::test]
async fn forwards_selection_and_returns_hook_response() {
    let mut ctx = context();
    ctx.agent_control_hook = Some(Arc::new(Picker));
    for (tool, args, expected) in [
        (ModelPickerTool::List, json!({}), Value::Null),
        (ModelPickerTool::Select, json!({"id":"m"}), json!("m")),
    ] {
        let result = tool.execute(&ctx, args).await.unwrap();
        assert!(result.ok);
        assert_eq!(
            serde_json::from_slice::<Value>(&result.stdout).unwrap(),
            json!({"selection": expected})
        );
    }
    let rejected = ModelPickerTool::Select
        .execute(&ctx, json!({"id":"unknown"}))
        .await
        .unwrap();
    assert!(!rejected.ok);
}

#[tokio::test]
async fn rejects_invalid_arguments_before_looking_up_hook() {
    use ModelPickerTool::{List, Select};
    let ctx = context();
    for (tool, args) in [
        (List, json!({"target":"peer"})),
        (List, json!({"id":"m"})),
        (List, json!([])),
        (Select, json!({})),
        (Select, json!({"id":1})),
        (Select, json!({"id":"m","target":"peer"})),
        (Select, json!({"id":"m","extra":null})),
    ] {
        assert!(matches!(
            tool.execute(&ctx, args).await,
            Err(ToolError::InvalidArguments(_))
        ));
    }
    assert!(!List.execute(&ctx, json!({})).await.unwrap().ok);
}

#[test]
fn model_picker_is_agent_only_without_cross_agent_permissions() {
    let catalog = ToolCatalog::new();
    for profile in [ToolProfile::Agent, ToolProfile::Core, ToolProfile::Engine] {
        let visible = catalog.visible_tools_with_permissions(profile, &ToolConfig::default(), None);
        for name in ["list_models", "select_model"] {
            let entry = visible.iter().find(|def| def.name == name);
            assert_eq!(entry.is_some(), profile == ToolProfile::Agent);
            if let Some(def) = entry {
                assert_eq!(def.input_schema["additionalProperties"], false);
                assert!(def.input_schema["properties"].get("target").is_none());
            }
        }
    }
}
