use super::*;

/// Hook that records the delivery mode `send_to_agent` passed.
#[derive(Default)]
struct DeliveryHook {
    captured: std::sync::Mutex<Option<Option<DeliveryMode>>>,
}

#[async_trait]
impl crate::tool::AgentControlHook for DeliveryHook {
    async fn deliver_message(&self, message: AgentMessage<'_>) -> Result<(), String> {
        *self.captured.lock().unwrap() = Some(message.delivery);
        Ok(())
    }

    async fn lifecycle(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: &str,
    ) -> Result<(), String> {
        Ok(())
    }

    async fn delegate_task(
        &self,
        _: &str,
        _: Option<&str>,
        _: Option<&str>,
        _: &str,
        _: Option<&serde_json::Value>,
        _: Option<&str>,
    ) -> Result<(), String> {
        Ok(())
    }
}

async fn sent_with(args: serde_json::Value) -> (ToolResult, Option<Option<DeliveryMode>>) {
    let hook = Arc::new(DeliveryHook::default());
    let mut tctx = control_ctx();
    tctx.agent_control_hook = Some(hook.clone());
    let result = SendToAgentTool.execute(&tctx, args).await;
    let captured = hook.captured.lock().unwrap().take();
    (result.expect("execute"), captured)
}

#[tokio::test]
async fn send_to_agent_forwards_the_delivery_mode() {
    for (word, mode) in [
        ("inject", DeliveryMode::Inject),
        ("interrupt", DeliveryMode::Interrupt),
        ("queue", DeliveryMode::Queue),
    ] {
        let args = serde_json::json!({
            "agent_id": "target-id",
            "content": "keep the text tabs",
            "delivery": word,
        });
        let (result, captured) = sent_with(args).await;
        assert!(result.ok, "{word}");
        assert_eq!(captured, Some(Some(mode)), "{word}");
    }
}

#[tokio::test]
async fn send_to_agent_without_a_mode_leaves_it_to_the_host() {
    let args = serde_json::json!({ "agent_id": "target-id", "content": "hi" });
    let (result, captured) = sent_with(args).await;
    assert!(result.ok);
    assert_eq!(captured, Some(None));
}

#[tokio::test]
async fn send_to_agent_refuses_an_unknown_mode() {
    let hook = Arc::new(DeliveryHook::default());
    let mut tctx = control_ctx();
    tctx.agent_control_hook = Some(hook.clone());
    let args = serde_json::json!({
        "agent_id": "target-id",
        "content": "hi",
        "delivery": "later",
    });
    let refused = SendToAgentTool.execute(&tctx, args).await;
    assert!(matches!(refused, Err(ToolError::InvalidArguments(_))));
    assert!(hook.captured.lock().unwrap().is_none(), "nothing sent");
}

#[test]
fn the_schema_and_description_explain_the_modes() {
    let definition = SendToAgentTool::definition();
    let delivery = &definition.input_schema["properties"]["delivery"];
    assert_eq!(
        delivery["enum"],
        serde_json::json!(["inject", "interrupt", "queue"])
    );
    for word in ["`inject`", "`interrupt`", "`queue`"] {
        assert!(definition.description.contains(word), "{word}");
    }
}
