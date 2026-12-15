use super::*;
use crate::hub::request::{chat_request, TurnAsk};
use crate::hub::turn::ws_url;

#[test]
fn choose_binary_prefers_env_then_cloud_home_then_running_exe() {
    let home = tempfile::tempdir().expect("tempdir");
    let exe = PathBuf::from("/usr/bin/aura-running");
    let env = PathBuf::from("/opt/aura-linux");

    // Nothing built in the cloud home: the running executable.
    assert_eq!(
        choose_binary(None, home.path(), Some(exe.clone())),
        AuraBinary::Upload(exe.clone())
    );
    assert_eq!(
        choose_binary(None, home.path(), None),
        AuraBinary::Installed
    );

    // A build in the cloud home wins over the running executable.
    let built = crate::snapshots::cloud_binary_path(home.path());
    std::fs::create_dir_all(built.parent().expect("parent")).expect("mkdir");
    std::fs::write(&built, b"elf").expect("write");
    assert_eq!(
        choose_binary(None, home.path(), Some(exe.clone())),
        AuraBinary::Upload(built)
    );

    // AURA_CLOUD_BINARY wins over both.
    assert_eq!(
        choose_binary(Some(&env), home.path(), Some(exe)),
        AuraBinary::Upload(env)
    );
}

#[test]
fn stream_frames_map_to_events() {
    assert_eq!(
        map_outbound(OutboundMessage::TextDelta(TextDelta { text: "hi".into() })),
        Some(RemoteEvent::Text("hi".into()))
    );
    assert_eq!(
        map_outbound(OutboundMessage::ToolUseStart(ToolUseStart {
            id: "1".into(),
            name: "read_file".into()
        })),
        Some(RemoteEvent::ToolStart {
            id: "1".into(),
            name: "read_file".into()
        })
    );
    let call_end = OutboundMessage::IterationComplete(aura_core_protocol::IterationComplete {
        iteration: 0,
        input_tokens: 100,
        output_tokens: 10,
    });
    assert_eq!(map_outbound(call_end), Some(RemoteEvent::ModelCallEnd));
    let fatal = OutboundMessage::Error(ErrorMsg {
        code: "x".into(),
        message: "boom".into(),
        recoverable: false,
        support_id: None,
    });
    assert_eq!(
        map_outbound(fatal),
        Some(RemoteEvent::Failed("boom".into()))
    );
    assert_eq!(
        map_outbound(OutboundMessage::ToolOutput(ToolOutputMsg {
            id: "1".into(),
            chunk: "line\n".into(),
        })),
        Some(RemoteEvent::ToolOutput {
            id: "1".into(),
            chunk: "line\n".into(),
        })
    );
}

#[test]
fn soft_errors_and_model_retries_reach_the_user() {
    let soft = OutboundMessage::Error(ErrorMsg {
        code: "rate_limit".into(),
        message: "Rate limited: slow down".into(),
        recoverable: true,
        support_id: None,
    });
    assert_eq!(
        map_outbound(soft),
        Some(RemoteEvent::Warning("Rate limited: slow down".into()))
    );
    let retrying = "Retrying in 8s after a 529 overload (attempt 4)";
    assert_eq!(
        map_outbound(progress("model_retrying", Some(retrying))),
        Some(RemoteEvent::Status(retrying.into()))
    );
    assert_eq!(map_outbound(progress("model_retrying", None)), None);
    assert_eq!(
        map_outbound(progress("todos_updated", Some("[]"))),
        Some(RemoteEvent::Todos(Vec::new()))
    );
    let list = r#"[{"id":"a","content":"First","status":"completed"}]"#;
    let Some(RemoteEvent::Todos(todos)) = map_outbound(progress("todos_updated", Some(list)))
    else {
        panic!("the todo list reaches the hub");
    };
    assert_eq!(todos[0].id, "a");
    assert!(todos[0].status.is_closed());
    assert_eq!(
        map_outbound(progress("todos_updated", Some("not json"))),
        None
    );
    let notice = aura_agent::PlanFallbackNotice {
        model: "claude/claude-opus-4-7".into(),
        twin: "aura-claude-opus-4-7".into(),
        until: 42,
        restored: false,
    };
    let json = serde_json::to_string(&notice).expect("json");
    assert_eq!(
        map_outbound(progress(aura_agent::PROGRESS_PLAN_FALLBACK, Some(&json))),
        Some(RemoteEvent::PlanFallback(notice))
    );
    assert_eq!(
        map_outbound(progress(
            aura_agent::PROGRESS_PLAN_FALLBACK,
            Some("not json")
        )),
        None
    );
}

#[test]
fn a_call_moved_to_another_plan_account_reaches_the_user() {
    let switch = |reason: &str| {
        let notice = serde_json::json!({
            "plan": "claude", "from": "a@x.com", "to": "b@x.com", "reason": reason, "window": "5h"
        });
        map_outbound(progress(
            aura_agent::PROGRESS_PLAN_SWITCH,
            Some(&notice.to_string()),
        ))
    };
    assert_eq!(
        switch("sign_in"),
        Some(RemoteEvent::Warning(
            "Claude plan a@x.com could not sign in; continuing on b@x.com.".into()
        ))
    );
    assert_eq!(
        switch("near"),
        Some(RemoteEvent::Status(
            "Claude plan a@x.com is close to its 5-hour limit; continuing on b@x.com.".into()
        )),
        "only close to a limit: a note, not a warning"
    );
}

fn progress(stage: &str, message: Option<&str>) -> OutboundMessage {
    OutboundMessage::Progress(aura_core_protocol::ProgressMsg {
        stage: stage.into(),
        tool_name: None,
        elapsed_ms: None,
        message: message.map(Into::into),
        reset_text_bytes: None,
        reset_thinking_bytes: None,
    })
}

#[test]
fn a_turn_carries_its_agents_plan_limit_fallback() {
    let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
    assert_eq!(request.model.plan_limit_fallback, None, "the node's own");
    let ask = TurnAsk {
        plan_limit_fallback: Some("zos".into()),
        auth_jwt: Some("zos-jwt".into()),
        ..TurnAsk::default()
    };
    let request = chat_request(AgentId::new([1; 32]), &ask);
    assert_eq!(request.model.plan_limit_fallback.as_deref(), Some("zos"));
    assert_eq!(request.auth_jwt.as_deref(), Some("zos-jwt"));
}

#[test]
fn a_cloud_turn_asks_its_node_for_no_step_limit() {
    let request = chat_request(AgentId::new([1; 32]), &TurnAsk::default());
    assert_eq!(request.model.max_turns, Some(u32::MAX));
}

#[test]
fn urls_and_requests() {
    assert_eq!(
        ws_url("https://m.boxd.sh", "/v1/mesh"),
        "wss://m.boxd.sh/v1/mesh"
    );
    assert_eq!(
        ws_url("http://127.0.0.1:8080", "/stream/1"),
        "ws://127.0.0.1:8080/stream/1"
    );
    let ask = TurnAsk {
        model: Some("gate".into()),
        ..TurnAsk::default()
    };
    let request = chat_request(AgentId::new([1; 32]), &ask);
    assert_eq!(
        request.agent_identity.partition_id,
        Some(AgentId::new([1; 32]).to_hex())
    );
    assert_eq!(request.model.title_model, None);
    assert_eq!(
        request.workspace.project_path.as_deref(),
        Some(WORKSPACE_DIR)
    );
    assert_eq!(request.agent_identity.system_prompt, None, "the node's own");
    assert_eq!(request.tool_permissions, None);
    let json = serde_json::to_string(&request).expect("json");
    assert!(!json.contains("bxd_"), "{json}");
}

#[test]
fn a_turn_brings_its_agents_prompt_and_turns_off_what_it_leaves_out() {
    use aura_core_protocol::ToolStateWire;
    let ask = TurnAsk {
        system_prompt: Some("<channel slug=\"site\">…</channel>".into()),
        tools_off: vec!["write_file".into(), "run_command".into()],
        ..TurnAsk::default()
    };
    let request = chat_request(AgentId::new([1; 32]), &ask);
    let prompt = request
        .agent_identity
        .system_prompt
        .expect("its own prompt");
    assert!(
        prompt.starts_with("<channel slug=\"site\">…</channel>"),
        "{prompt}"
    );
    assert!(
        prompt.contains(&format!("Your workspace root is `{WORKSPACE_DIR}`")),
        "the node leaves that out of a prompt it is given: {prompt}"
    );
    let off = request.tool_permissions.expect("tools off").per_tool;
    assert_eq!(
        off.into_iter().collect::<Vec<_>>(),
        [
            ("run_command".to_string(), ToolStateWire::Off),
            ("write_file".to_string(), ToolStateWire::Off),
        ]
    );
}

#[test]
fn project_defaults_persist() {
    let (hub, _fake, dir) = hub();
    assert_eq!(hub.project_default("p1"), Placement::Local);
    hub.set_project_default("p1", Placement::Cloud);
    drop(hub);
    let store: Arc<dyn Store> =
        Arc::new(RocksStore::open(dir.path().join("db2"), false).expect("open"));
    let again = CloudHub::new(
        CloudConfig::defaults(),
        store,
        dir.path().join("cloud"),
        Arc::new(FakeProvider::new()),
        AuraBinary::Installed,
    )
    .expect("hub");
    assert_eq!(again.project_default("p1"), Placement::Cloud);
}

#[tokio::test]
async fn a_turn_is_marked_before_its_prompt_goes_out_and_unmarked_if_it_never_did() {
    use crate::hub::marks::TurnMark;
    let (hub, fake, dir) = hub();
    let agent = AgentId::new([7; 32]);
    let hex = agent.to_hex();
    adopt_machine(&hub, &fake, agent, dir.path(), None).await;
    let mark = |run: &str| TurnMark {
        run_id: run.into(),
        started_ms: 0,
        head: 3,
        label: "Fix the build".into(),
        model: None,
        titled: false,
    };

    let sent = hub
        .send_marked(agent, mark("run-1"), async {
            // A hub that dies here, as the prompt goes out, leaves the
            // turn marked for the next to follow.
            assert!(hub.turn_marked(&hex), "marked before the send");
            Ok::<(), ()>(())
        })
        .await;
    assert!(sent.is_ok());
    assert!(hub.turn_marked(&hex), "marked while it runs");
    hub.end_turn_mark(agent, "run-1");

    let failed = hub
        .send_marked(agent, mark("run-2"), async {
            Err::<(), _>("socket closed")
        })
        .await;
    assert_eq!(failed, Err("socket closed"));
    assert!(
        !hub.turn_marked(&hex),
        "a prompt never sent started no turn"
    );
}

#[test]
fn a_model_calls_usage_comes_through_and_a_bad_one_is_dropped() {
    let notice = aura_agent::ModelCallNotice {
        model: "claude-sonnet-4-5".into(),
        input_tokens: 900,
        output_tokens: 40,
        ..aura_agent::ModelCallNotice::default()
    };
    let json = serde_json::to_string(&notice).expect("json");
    assert_eq!(
        map_outbound(progress(aura_agent::PROGRESS_MODEL_CALL, Some(&json))),
        Some(RemoteEvent::ModelCall(notice))
    );
    assert_eq!(
        map_outbound(progress(aura_agent::PROGRESS_MODEL_CALL, Some("not json"))),
        None
    );
}
