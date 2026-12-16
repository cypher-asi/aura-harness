//! A message of the user sent urgently ([`AgentRunnerHandle::send_urgent_input`])
//! stops the model call under way, so the turn reads it at once instead
//! of after the call: the call keeps the blocks it finished, a tool call
//! it wrote but never ran says so, and the next call answers the message.

use super::*;

use crate::session::input_queue::InputQueue;
use crate::session::SessionId;
use crate::{AgentLoopResult, AgentRunnerHandle, UserInput};
use aura_model::{OutputItem, ResponseEvent, ResponseEventStream, StreamError};
use futures_util::StreamExt;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

const URGENT: &str = "stop work for now and commit your changes";
const ANSWER: &str = "Stopping, committing now.";

/// What the first call streams before the user's message arrives.
#[derive(Clone, Copy)]
enum FirstCall {
    /// A finished text block and a finished `read_file` call, then the
    /// start of another sentence.
    FinishedBlocks,
    /// Nothing but thinking that never finishes.
    OnlyThinking,
}

/// Streams [`FirstCall`] on its first call, sends [`URGENT`] through
/// `queue` and then never ends that stream; answers [`ANSWER`] after.
struct InterruptedModel {
    queue: Arc<InputQueue>,
    first: FirstCall,
    calls: AtomicUsize,
    requests: Mutex<Vec<ModelRequest>>,
}

impl InterruptedModel {
    fn new(queue: Arc<InputQueue>, first: FirstCall) -> Self {
        Self {
            queue,
            first,
            calls: AtomicUsize::new(0),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<ModelRequest> {
        self.requests.lock().unwrap().clone()
    }

    /// The first call's stream: `events`, then the user's message, then
    /// silence the call never gets past.
    fn first_stream(&self) -> ResponseEventStream {
        let events: Vec<ResponseEvent> = match self.first {
            FirstCall::FinishedBlocks => vec![
                ResponseEvent::OutputItemDone(OutputItem::Message {
                    text: "Looking at the tests.".into(),
                }),
                ResponseEvent::OutputItemDone(OutputItem::ToolUse {
                    id: "toolu_read".into(),
                    name: "read_file".into(),
                    input: serde_json::json!({ "path": "src/lib.rs" }),
                }),
                ResponseEvent::OutputTextDelta("Next I will".into()),
            ],
            FirstCall::OnlyThinking => vec![ResponseEvent::OutputThinkingDelta("Hmm".into())],
        };
        let queue = Arc::clone(&self.queue);
        let message = futures_util::stream::once(async move {
            queue
                .push_urgent(UserInput::Message(URGENT.into()))
                .await
                .expect("queue is open");
            ResponseEvent::Keepalive(aura_model::StreamPhase::Ping)
        });
        let items = futures_util::stream::iter(events)
            .chain(message)
            .chain(futures_util::stream::pending())
            .map(Ok::<ResponseEvent, StreamError>);
        Box::pin(items)
    }
}

#[async_trait::async_trait]
impl ModelProvider for InterruptedModel {
    fn name(&self) -> &'static str {
        "interrupted-model"
    }

    async fn complete(&self, _request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        Ok(ModelResponse::new(
            StopReason::EndTurn,
            Message::assistant(ANSWER),
            Usage::new(80, 20),
            ProviderTrace::new("interrupted-model", 0),
        ))
    }

    async fn complete_response_stream(
        &self,
        request: ModelRequest,
    ) -> Result<ResponseEventStream, ReasonerError> {
        self.requests.lock().unwrap().push(request.clone());
        if self.calls.fetch_add(1, Ordering::SeqCst) == 0 {
            return Ok(self.first_stream());
        }
        let response = self.complete(request).await?;
        Ok(aura_model::response_stream_from_response(response))
    }

    async fn health_check(&self) -> bool {
        true
    }
}

/// Never runs a tool: a call the stopped stream wrote must not run.
struct NoTools;

#[async_trait::async_trait]
impl AgentToolExecutor for NoTools {
    async fn execute(&self, _tool_calls: &[ToolCallInfo]) -> Vec<ToolCallResult> {
        panic!("a tool call of the stopped model call ran");
    }
}

/// Run a turn whose first call `first` streams and is stopped by the
/// user's message; the model, the result and how long the turn took.
async fn run_interrupted(first: FirstCall) -> (InterruptedModel, AgentLoopResult, Duration) {
    let cancel = CancellationToken::new();
    let handle = AgentRunnerHandle::new(SessionId::new_v4(), cancel.clone());
    let model = InterruptedModel::new(handle.queue(), first);
    let agent = AgentLoop::new(AgentLoopConfig {
        system_prompt: "test agent".to_string(),
        ..AgentLoopConfig::for_agent("claude-test-model")
    });
    let options = crate::agent_loop::RunOptions {
        event_tx: None,
        cancellation_token: Some(cancel),
        handle: Some(&handle),
    };
    let tools = vec![ToolDefinition::new(
        "read_file",
        "Read a file",
        serde_json::json!({"type": "object"}),
    )];
    let started = Instant::now();
    let run = agent.run_with_session(
        &model,
        &NoTools,
        vec![Message::user("fix the tests")],
        tools,
        options,
    );
    // Without the interrupt the first call never ends.
    let result = tokio::time::timeout(Duration::from_secs(10), run)
        .await
        .expect("the user's message stopped the model call")
        .expect("the turn ends well");
    (model, result, started.elapsed())
}

fn says(request: &ModelRequest, text: &str) -> bool {
    serde_json::to_string(&*request.messages).is_ok_and(|json| json.contains(text))
}

#[tokio::test]
async fn an_urgent_message_stops_the_call_and_is_answered_next() {
    let (model, result, took) = run_interrupted(FirstCall::FinishedBlocks).await;

    assert!(took < Duration::from_secs(1), "took {took:?}");
    let requests = model.requests();
    assert_eq!(requests.len(), 2, "one call stopped, one answering");
    let next = &requests[1];
    assert!(says(next, URGENT), "the next call reads the message");
    assert!(says(next, "Looking at the tests."), "finished text is kept");
    assert!(
        says(next, "[INTERRUPTED] Not run"),
        "the call it wrote says it never ran"
    );
    assert!(
        !says(next, "Next I will"),
        "the unfinished block is dropped"
    );
    assert!(result.total_text.contains(ANSWER));
}

#[tokio::test]
async fn a_call_stopped_before_it_finished_anything_leaves_no_trace() {
    let (model, result, took) = run_interrupted(FirstCall::OnlyThinking).await;

    assert!(took < Duration::from_secs(1), "took {took:?}");
    let requests = model.requests();
    assert_eq!(requests.len(), 2);
    let next = &requests[1];
    assert!(says(next, URGENT));
    let assistant_turns = next
        .messages
        .iter()
        .filter(|m| m.role == aura_model::Role::Assistant)
        .count();
    assert_eq!(assistant_turns, 0, "nothing of the stopped call is kept");
    assert!(result.total_text.contains(ANSWER));
}

#[tokio::test]
async fn plain_input_waits_for_the_call_to_finish() {
    let cancel = CancellationToken::new();
    let queue = InputQueue::new(SessionId::new_v4(), cancel);
    queue
        .push(UserInput::Message("later".into()))
        .await
        .unwrap();
    let woke = tokio::time::timeout(Duration::from_millis(50), queue.urgent()).await;
    assert!(woke.is_err(), "only urgent input stops a call");
}
