//! Text a hub sends into a turn under way (`turn_input`) is part of the
//! conversation the next run continues: the turn's model takes it before
//! the turn ends, and the record and the checkpoint keep it. With no turn
//! under way it is dropped.

use super::*;
use aura_core_protocol::{MessageOrigin, TurnInput};
use aura_core_types::PromptOrigin;

const INPUT: &str = "[harness] main moved: rebase first.";

/// A model answering `replies` in order, each slowly enough for a test to
/// send the turn more while it waits.
fn slow(replies: &[&str]) -> Arc<Recording> {
    let responses = replies.iter().map(|reply| MockResponse::text(*reply));
    Arc::new(Recording {
        script: MockProvider::new()
            .with_responses(responses.collect())
            .with_latency(300),
        requests: Mutex::default(),
    })
}

/// A run for `agent`'s turns, as the hub starts one.
async fn start(ctx: WsContext, agent: AgentId) -> (Arc<ChatRunHandle>, ChatRunRegistry) {
    let workspace = ctx.workspace_base.join("agent");
    std::fs::create_dir_all(&workspace).expect("workspace");
    let session = prepare_chat_session(hub_request(agent, &workspace), &ctx)
        .await
        .expect("prepare");
    let registry: ChatRunRegistry = Arc::new(DashMap::new());
    let handle = spawn_chat_run(session, ctx, "run-1".to_string(), registry.clone());
    (handle, registry)
}

async fn send(handle: &ChatRunHandle, message: InboundMessage) {
    handle.commands.send(message).await.expect("send");
}

fn prompt(content: &str) -> InboundMessage {
    InboundMessage::UserMessage(UserMessage {
        content: content.into(),
        tool_hints: None,
        attachments: None,
        origin: Some(MessageOrigin::Agent {
            agent_id: None,
            code: "COO7".into(),
            name: "coordinator".into(),
        }),
    })
}

fn input(content: &str) -> InboundMessage {
    InboundMessage::TurnInput(TurnInput {
        content: content.into(),
        origin: Some(MessageOrigin::Harness),
        stop_commands: false,
    })
}

/// Input of `content` from the user, which cuts the turn's commands short.
fn stopping_input(content: &str) -> InboundMessage {
    InboundMessage::TurnInput(TurnInput {
        content: content.into(),
        origin: Some(MessageOrigin::User),
        stop_commands: true,
    })
}

/// Wait until the turn's first model call is under way.
async fn asked(provider: &Recording) {
    for _ in 0..250 {
        if !provider.requests.lock().is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the turn never called its model");
}

async fn stop(handle: &ChatRunHandle, registry: &ChatRunRegistry) {
    handle.shutdown.cancel();
    for _ in 0..250 {
        if !registry.contains_key("run-1") {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("the run did not stop");
}

/// The record's prompts and replies, in order.
fn said(store: &RocksStore, agent: AgentId) -> Vec<(TransactionType, String)> {
    record(store, agent)
        .into_iter()
        .filter(|e| {
            matches!(
                e.tx.tx_type,
                TransactionType::UserPrompt | TransactionType::AgentMsg
            )
        })
        .map(|e| {
            let text = String::from_utf8_lossy(&e.tx.payload).into_owned();
            (e.tx.tx_type, text)
        })
        .collect()
}

/// The origins the record's prompts carry, in order.
fn recorded_origins(store: &RocksStore, agent: AgentId) -> Vec<Option<PromptOrigin>> {
    record(store, agent)
        .into_iter()
        .filter(|e| e.tx.tx_type == TransactionType::UserPrompt)
        .map(|e| e.tx.prompt_payload().and_then(|prompt| prompt.origin))
        .collect()
}

#[tokio::test]
async fn input_sent_into_a_turn_is_taken_recorded_and_checkpointed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Arc::new(RocksStore::open(dir.path().join("db"), false).expect("store"));
    let provider = slow(&["Working on it.", "Rebased, then fixed it."]);
    let agent = AgentId::new([9; 32]);

    let (handle, registry) = start(node(dir.path(), &store, &provider), agent).await;
    send(&handle, prompt("Fix the build.")).await;
    asked(&provider).await;
    send(&handle, input(INPUT)).await;
    // Fails on a refusal such as `turn_in_progress`.
    wait_for_turn_end(&handle).await;
    stop(&handle, &registry).await;

    let request = provider.request_for(INPUT);
    assert!(says(&request, "Fix the build."), "{request:?}");
    assert!(says(&request, "Working on it."), "{request:?}");
    let said = said(&store, agent);
    let taken = said
        .iter()
        .position(|(kind, text)| *kind == TransactionType::UserPrompt && text.contains(INPUT))
        .expect("the input is recorded");
    let reply = said
        .iter()
        .rposition(|(kind, _)| *kind == TransactionType::AgentMsg)
        .expect("the reply is recorded");
    assert!(taken < reply, "the input comes before the reply: {said:?}");
    assert_eq!(
        recorded_origins(&store, agent),
        [
            Some(PromptOrigin::agent(None, "COO7", "coordinator")),
            Some(PromptOrigin::Harness)
        ],
        "each prompt is recorded with the sender the hub named"
    );
    let saved = Checkpoints::new(dir.path())
        .load_current(agent)
        .expect("a checkpoint");
    assert!(aura_agent::took_input(&saved.messages, INPUT));
    assert_eq!(saved.record_seq, store.get_head_seq(agent).expect("head"));
}

#[tokio::test]
async fn input_with_no_turn_under_way_starts_none_and_is_dropped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Arc::new(RocksStore::open(dir.path().join("db"), false).expect("store"));
    let provider = slow(&["Fixed."]);
    let agent = AgentId::new([10; 32]);

    let (handle, registry) = start(node(dir.path(), &store, &provider), agent).await;
    send(&handle, input(INPUT)).await;
    send(&handle, prompt("Fix the build.")).await;
    wait_for_turn_end(&handle).await;
    stop(&handle, &registry).await;

    let requests = provider.requests.lock();
    assert_eq!(requests.len(), 1, "only the prompt's turn ran");
    assert!(!says(&requests[0], INPUT), "{:?}", requests[0]);
    let said = said(&store, agent);
    assert!(
        !said.iter().any(|(_, text)| text.contains(INPUT)),
        "{said:?}"
    );
}

/// While a command `agent`'s tool call runs, send its turn `message`;
/// returns whether that cut the command short.
async fn cuts_the_command(agent: AgentId, message: InboundMessage) -> bool {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Arc::new(RocksStore::open(dir.path().join("db"), false).expect("store"));
    let provider = slow(&["Waiting."]);
    let command = aura_exec_tools::register_tool_command(&agent.to_hex());

    let (handle, registry) = start(node(dir.path(), &store, &provider), agent).await;
    send(&handle, prompt("Wait for the build.")).await;
    asked(&provider).await;
    send(&handle, message).await;
    wait_for_turn_end(&handle).await;
    stop(&handle, &registry).await;

    let cut = aura_exec_tools::command_was_interrupted(&agent.to_hex());
    drop(command);
    cut
}

#[tokio::test]
async fn a_user_s_input_cuts_the_turn_s_running_command_short() {
    let agent = AgentId::new([11; 32]);
    assert!(cuts_the_command(agent, stopping_input("Stop and commit.")).await);
}

#[tokio::test]
async fn a_notice_into_the_turn_leaves_its_running_command_alone() {
    let agent = AgentId::new([12; 32]);
    assert!(!cuts_the_command(agent, input(INPUT)).await);
}

/// How long each model call of [`a_user_s_input_stops_the_model_call_under_way`]
/// takes: long enough that waiting for it would show.
const LONG_CALL_MS: u64 = 2_000;

#[tokio::test]
async fn a_user_s_input_stops_the_model_call_under_way() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = Arc::new(RocksStore::open(dir.path().join("db"), false).expect("store"));
    let responses = ["Working on it.", "Stopping, committing now."];
    let provider = Arc::new(Recording {
        script: MockProvider::new()
            .with_responses(responses.iter().map(|r| MockResponse::text(*r)).collect())
            .with_latency(LONG_CALL_MS),
        requests: Mutex::default(),
    });
    let agent = AgentId::new([13; 32]);

    let (handle, registry) = start(node(dir.path(), &store, &provider), agent).await;
    send(&handle, prompt("Fix the build.")).await;
    asked(&provider).await;
    let sent = std::time::Instant::now();
    send(&handle, stopping_input("Stop and commit.")).await;
    let read_after = loop {
        if provider
            .requests
            .lock()
            .iter()
            .any(|r| says(r, "Stop and commit."))
        {
            break sent.elapsed();
        }
        assert!(sent.elapsed() < Duration::from_secs(5), "never read");
        tokio::time::sleep(Duration::from_millis(10)).await;
    };
    wait_for_turn_end(&handle).await;
    stop(&handle, &registry).await;

    assert!(
        read_after < Duration::from_secs(1),
        "the model got the message after {read_after:?}, not after its {LONG_CALL_MS} ms call"
    );
}
