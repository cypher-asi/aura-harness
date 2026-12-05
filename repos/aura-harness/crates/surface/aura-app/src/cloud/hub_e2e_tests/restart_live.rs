//! A turn reconnected to after Aura reopened streams live, as a turn
//! asked from here does: the model's thinking shows as it comes, then its
//! steps, whether or not the node marks where its replay ends.

use super::restart::{brief, follow_in_chat, left_running};
use super::*;
use aura_model::{
    MockProvider, MockResponse, ModelProvider, ModelRequest, ModelResponse, ReasonerError,
    StopReason, StreamEvent, StreamEventStream, Usage,
};
use aura_ui::UiCommand;
use futures_util::StreamExt;

/// Lines of the first call's thought, streamed one at a time.
const THOUGHT_LINES: usize = 80;
/// How long each line of the thought takes: the thought lasts eight
/// seconds, and streams on without a pause well past the next hub's
/// reconnect, in the middle of it.
const THOUGHT_LINE_MS: u64 = 100;

/// A model that thinks aloud, slowly, then lists files; once the tool
/// answered it replies.
struct SlowThinker;

impl SlowThinker {
    /// What it answers `request` with.
    fn answer(request: &ModelRequest) -> MockResponse {
        let answered = request.messages.iter().any(|message| {
            message
                .content
                .iter()
                .any(|block| matches!(block, ContentBlock::ToolResult { .. }))
        });
        if answered {
            return MockResponse::text("done");
        }
        let thought: String = (0..THOUGHT_LINES)
            .map(|line| format!("weighing step {line}\n"))
            .collect();
        MockResponse {
            stop_reason: StopReason::ToolUse,
            content: vec![
                ContentBlock::Thinking {
                    thinking: thought,
                    signature: None,
                },
                ContentBlock::tool_use("t1", "list_files", serde_json::json!({ "path": "." })),
            ],
            usage: Usage::new(100, 50),
        }
    }
}

/// `events` with each thinking delta streamed a line at a time, a line
/// every [`THOUGHT_LINE_MS`].
fn slowly(events: StreamEventStream) -> StreamEventStream {
    let lines = events.flat_map(|event| {
        let parts: Vec<Result<StreamEvent, ReasonerError>> = match event {
            Ok(StreamEvent::ThinkingDelta { thinking }) => thinking
                .split_inclusive('\n')
                .map(|line| {
                    Ok(StreamEvent::ThinkingDelta {
                        thinking: line.to_string(),
                    })
                })
                .collect(),
            other => vec![other],
        };
        futures_util::stream::iter(parts)
    });
    Box::pin(lines.then(|event| async move {
        if matches!(event, Ok(StreamEvent::ThinkingDelta { .. })) {
            tokio::time::sleep(Duration::from_millis(THOUGHT_LINE_MS)).await;
        }
        event
    }))
}

#[async_trait::async_trait]
impl ModelProvider for SlowThinker {
    fn name(&self) -> &'static str {
        "mock"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        let answer = Self::answer(&request);
        MockProvider::new()
            .with_default_response(answer)
            .complete(request)
            .await
    }

    async fn complete_streaming(
        &self,
        request: ModelRequest,
    ) -> Result<StreamEventStream, ReasonerError> {
        let answer = Self::answer(&request);
        let events = MockProvider::new()
            .with_default_response(answer)
            .complete_streaming(request)
            .await?;
        Ok(slowly(events))
    }

    async fn health_check(&self) -> bool {
        true
    }
}

/// A hub whose agent's machine runs a node whose model is
/// [`SlowThinker`]; a node from before the replay marker unless `marks`.
async fn placed_thinking(marks: bool) -> Placed {
    let node_dir = tempfile::tempdir().expect("tempdir");
    let model = Arc::new(SlowThinker);
    let node = if marks {
        TestNode::serve_with(node_dir.path(), model).await
    } else {
        TestNode::serve_unmarked(node_dir.path(), model).await
    };
    placed_on(
        CloudConfig::defaults(),
        TestNode::exec_handler,
        (node, node_dir),
    )
    .await
}

/// Leave a thinking turn running as Aura quits, follow it from the next
/// hub through the chat, and check the chat shows its thought and its
/// step as they happen.
async fn thinking_streams_after_a_reopen(marks: bool) {
    let p = placed_thinking(marks).await;
    p.import().await;
    let mark = left_running(&p).await;
    let hub = p.restarted().await;
    let (said, sent) = follow_in_chat(&hub, p.agent, mark).await;
    let shown = brief(&said);

    let at = |is: &dyn Fn(&RemoteEvent) -> bool, what: &str| {
        said.iter()
            .position(is)
            .unwrap_or_else(|| panic!("never {what}: {shown:?}"))
    };
    let caught_up = at(&|e| matches!(e, RemoteEvent::CaughtUp), "caught up");
    let thought = at(
        &|e| matches!(e, RemoteEvent::Thinking(_)),
        "streamed thinking",
    );
    let step = at(
        &|e| matches!(e, RemoteEvent::ToolStart { name, .. } if name == "list_files"),
        "streamed its step",
    );
    assert!(
        caught_up < thought && thought < step,
        "live from the catch-up, the thought before its step: {shown:?}"
    );

    let in_chat = |is: &dyn Fn(&UiCommand) -> bool| sent.iter().position(is);
    let thinking =
        in_chat(&|c| matches!(c, UiCommand::AppendThinking(t) if t.contains("weighing")));
    let tool = in_chat(&|c| matches!(c, UiCommand::ShowTool(tool) if tool.name == "list_files"));
    let complete = in_chat(&|c| matches!(c, UiCommand::Complete));
    let (Some(thinking), Some(tool), Some(complete)) = (thinking, tool, complete) else {
        panic!("the chat shows the thought and the step: {sent:?}");
    };
    assert!(thinking < tool && tool < complete, "{sent:?}");
    assert!(
        hub.unfinished_turns().is_empty(),
        "its mark goes once it ended"
    );
    hub.shutdown();
}

#[tokio::test]
async fn a_reconnected_turn_streams_its_thinking_from_a_node_that_marks_its_replay() {
    thinking_streams_after_a_reopen(true).await;
}

#[tokio::test]
async fn a_reconnected_turn_streams_its_thinking_from_a_node_that_never_marks_its_replay() {
    thinking_streams_after_a_reopen(false).await;
}

#[tokio::test]
async fn a_reconnected_turn_whose_stream_refuses_at_first_says_so_once_then_streams() {
    let p = placed_thinking(true).await;
    p.import().await;
    let mark = left_running(&p).await;
    // Its node refuses the next hub's first sockets to the run.
    p.node
        .refused_attaches
        .store(3, std::sync::atomic::Ordering::SeqCst);
    let hub = p.restarted().await;
    let (said, sent) = follow_in_chat(&hub, p.agent, mark).await;
    let shown = brief(&said);

    let warned = |event: &RemoteEvent| matches!(event, RemoteEvent::Warning(text) if text.contains("Could not attach to the turn's stream"));
    assert_eq!(
        said.iter().filter(|event| warned(event)).count(),
        1,
        "said once: {shown:?}"
    );
    assert!(
        sent.iter().any(
            |c| matches!(c, UiCommand::ShowWarning(text) if text.contains("Could not attach"))
        ),
        "the chat shows it: {sent:?}"
    );
    assert!(
        said.iter().any(|e| matches!(e, RemoteEvent::Thinking(_))),
        "then streams its thought: {shown:?}"
    );
    assert!(
        matches!(said.last(), Some(RemoteEvent::Done(_))),
        "{shown:?}"
    );
    hub.shutdown();
}
