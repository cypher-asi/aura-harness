//! Execution effort and terminal UI status regressions.
use super::Session;
use aura_core_protocol::{
    AgentCapabilities, AgentIdentity, AgentPermissionsWire, ModelSelection, ReasoningEffort,
    RuntimeRequest, RuntimeRequestType, WorkspaceLocation,
};
use aura_model::ThinkingEffort;

/// A chat request for `model`, signed in with `auth_jwt`.
fn chat(model: ModelSelection, auth_jwt: Option<&str>) -> RuntimeRequest {
    RuntimeRequest {
        r#type: RuntimeRequestType::Chat {
            conversation_messages: vec![],
        },
        agent_identity: AgentIdentity::default(),
        model,
        workspace: WorkspaceLocation::default(),
        project: None,
        agent_permissions: AgentPermissionsWire::default(),
        tool_permissions: None,
        agent_capabilities: AgentCapabilities::default(),
        auth_jwt: auth_jwt.map(str::to_string),
        user_id: "audit-probe".into(),
        mode: None,
    }
}

#[test]
fn the_hubs_plan_limit_fallback_reaches_the_turns_model_calls() {
    use aura_model::PlanLimitFallback;
    let directory = tempfile::tempdir().unwrap();
    let mut session = Session::new(directory.path().to_path_buf());
    let selection = |fallback: Option<&str>| ModelSelection {
        id: Some("claude/claude-opus-4-7".into()),
        plan_limit_fallback: fallback.map(str::to_string),
        ..Default::default()
    };
    session
        .apply_chat_runtime_request(chat(selection(Some("zos")), Some("zos-jwt")))
        .unwrap();
    let config = session.agent_loop_config();
    assert_eq!(config.plan_limit_fallback, Some(PlanLimitFallback::Zos));
    assert_eq!(config.auth_token.as_deref(), Some("zos-jwt"));

    session
        .apply_chat_runtime_request(chat(selection(None), None))
        .unwrap();
    assert_eq!(
        session.agent_loop_config().plan_limit_fallback,
        None,
        "a turn that says nothing leaves it to the node"
    );
}

#[test]
fn chat_effort_survives_worker_and_child_identity() {
    let directory = tempfile::tempdir().unwrap();
    let mut session = Session::new(directory.path().to_path_buf());
    let model = ModelSelection {
        id: Some("test-selected-model".into()),
        reasoning_effort: Some(ReasoningEffort::XHigh),
        ..Default::default()
    };
    session
        .apply_chat_runtime_request(chat(model, None))
        .unwrap();
    let direct = session.agent_loop_config();
    let worker_or_child = session.as_runtime_identity().into_loop_config();
    assert_eq!(direct.user_thinking_effort, Some(ThinkingEffort::XHigh));
    assert_eq!(worker_or_child.model, direct.model);
    assert_eq!(
        worker_or_child.user_thinking_effort,
        Some(ThinkingEffort::XHigh)
    );
}

#[tokio::test]
async fn exhausted_truncation_is_reported_to_ui_as_max_tokens() {
    use aura_agent::{
        types::{AgentToolExecutor, ToolCallInfo, ToolCallResult},
        AgentLoop, AgentLoopConfig,
    };
    use aura_model::{Message, MockProvider, MockResponse, StopReason};
    struct NoTools;
    #[async_trait::async_trait]
    impl AgentToolExecutor for NoTools {
        async fn execute(&self, _: &[ToolCallInfo]) -> Vec<ToolCallResult> {
            vec![]
        }
    }
    let provider = MockProvider::new()
        .with_response(MockResponse::text("Partial answer").with_stop_reason(StopReason::MaxTokens))
        .with_response(MockResponse::text("More partial").with_stop_reason(StopReason::MaxTokens))
        .with_response(MockResponse::text("Still partial").with_stop_reason(StopReason::MaxTokens));
    let result = AgentLoop::new(AgentLoopConfig::for_agent("test-model"))
        .run(&provider, &NoTools, vec![Message::user("explain")], vec![])
        .await
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut session = Session::new(directory.path().to_path_buf());
    let (sender, mut receiver) = tokio::sync::mpsc::channel(4);
    super::helpers::apply_turn_result(&mut session, &result, "probe", &sender, None).await;
    let event = receiver.recv().await.unwrap();
    match event {
        aura_core_protocol::OutboundMessage::AssistantMessageEnd(end) => {
            assert_eq!(end.stop_reason, "max_tokens");
        }
        other => panic!("unexpected event: {other:?}"),
    }
}
