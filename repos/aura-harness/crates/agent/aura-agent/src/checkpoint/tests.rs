use super::*;
use aura_exec_tools::todo::TodoStatus;

fn checkpoint(started_ms: u64, prompt: &str) -> SessionCheckpoint {
    SessionCheckpoint::new(
        started_ms,
        7,
        vec![Message::user(prompt), Message::assistant("done")],
        vec![TodoItem {
            id: "1".to_string(),
            content: "ship it".to_string(),
            status: TodoStatus::InProgress,
            assignee: None,
            proof: None,
            needs_user: None,
            after: None,
            paths: Vec::new(),
        }],
        SessionUsage {
            calls: 3,
            ..SessionUsage::default()
        },
    )
}

#[tokio::test]
async fn save_then_load_current() {
    let dir = tempfile::tempdir().unwrap();
    let checkpoints = Checkpoints::new(dir.path());
    let agent = AgentId::generate();

    assert!(checkpoints.load_current(agent).is_none());
    checkpoints
        .save(agent, &checkpoint(100, "first"))
        .await
        .unwrap();
    checkpoints
        .save(agent, &checkpoint(200, "second"))
        .await
        .unwrap();

    let current = checkpoints.load_current(agent).unwrap();
    assert_eq!(current.started_ms, 200);
    assert_eq!(current.record_seq, 7);
    assert_eq!(current.todos.len(), 1);
    assert_eq!(current.usage.calls, 3);

    let others = checkpoints.list(agent, Some(200));
    assert_eq!(others.len(), 1);
    assert_eq!(others[0].title, "first");
    assert_eq!(others[0].messages, 2);
}

#[tokio::test]
async fn the_session_at_rest_reads_alone_and_none_without_a_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let checkpoints = Checkpoints::new(dir.path());
    let agent = AgentId::generate();
    assert!(checkpoints.load_current_at_rest(agent).is_none());

    checkpoints
        .save(agent, &checkpoint(100, "first"))
        .await
        .unwrap();
    let rest = checkpoints.load_current_at_rest(agent).unwrap();
    assert_eq!(rest.started_ms, 100);
    assert_eq!(rest.usage.calls, 3);
    assert_eq!(rest.todos.len(), 1);
    assert_eq!(rest.todos[0].content, "ship it");
    assert_eq!(rest.todos[0].status, TodoStatus::InProgress);

    let file = dir
        .path()
        .join("sessions")
        .join(agent.to_hex())
        .join("100.json");
    std::fs::write(&file, br#"{"version":99,"started_ms":100,"todos":[]}"#).unwrap();
    assert!(
        checkpoints.load_current_at_rest(agent).is_none(),
        "unknown version"
    );
    std::fs::write(&file, b"{not json").unwrap();
    assert!(
        checkpoints.load_current_at_rest(agent).is_none(),
        "unreadable"
    );
}

#[tokio::test]
async fn unreadable_checkpoint_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let checkpoints = Checkpoints::new(dir.path());
    let agent = AgentId::generate();
    let agent_dir = dir.path().join("sessions").join(agent.to_hex());
    std::fs::create_dir_all(&agent_dir).unwrap();
    std::fs::write(agent_dir.join("5.json"), b"{not json").unwrap();
    std::fs::write(agent_dir.join(CURRENT), b"5").unwrap();

    assert!(checkpoints.load_current(agent).is_none());
    assert!(checkpoints.list(agent, None).is_empty());
}

#[test]
fn usage_counts_unpriced_calls_and_loads_without_them() {
    let mut usage = SessionUsage::default();
    usage.add(&SessionUsage {
        calls: 1,
        cost_usd: 0.1,
        priced: true,
        ..SessionUsage::default()
    });
    usage.add(&SessionUsage {
        calls: 1,
        unpriced_calls: 1,
        ..SessionUsage::default()
    });
    assert!(usage.priced);
    assert_eq!(usage.unpriced_calls, 1, "a part priced total says so");

    let old = r#"{"calls":2,"input_tokens":1,"cache_read_tokens":0,
        "cache_write_tokens":0,"output_tokens":1,"cost_usd":0.1,"priced":true}"#;
    let loaded: SessionUsage = serde_json::from_str(old).unwrap();
    assert_eq!(loaded.unpriced_calls, 0);
    assert!(loaded.priced);
}

#[test]
fn title_is_the_first_prompt_line() {
    let long = format!("{}\nsecond line", "a".repeat(100));
    let title = checkpoint(1, &long).title();
    assert_eq!(title.chars().count(), TITLE_CHARS + 1);
    assert!(title.ends_with('…'));
}

#[test]
fn a_dangling_tool_call_is_not_resumable() {
    let call = Message::new(
        Role::Assistant,
        vec![ContentBlock::ToolUse {
            id: "t1".to_string(),
            name: "read_file".to_string(),
            input: serde_json::json!({}),
        }],
    );
    assert!(!is_resumable(&[Message::user("hi"), call]));
    assert!(is_resumable(&[Message::user("hi")]));
}
