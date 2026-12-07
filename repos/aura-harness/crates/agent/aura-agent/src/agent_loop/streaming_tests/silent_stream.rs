//! A model stream that goes silent (`stream_event_timeout`) is sent
//! again inside the same sampling request, within seconds, instead of
//! ending the turn; never once a completed tool call was admitted, and
//! at most twice.

use aura_model::ThinkingEffort;
use futures_util::StreamExt;

use super::*;

/// Streams that send a little and then nothing, `silent_calls` times,
/// then answer. With `after_tool`, a completed `write_file` call comes
/// before the silence.
struct SilentProvider {
    calls: std::sync::atomic::AtomicUsize,
    silent_calls: usize,
    after_tool: bool,
    efforts: std::sync::Mutex<Vec<Option<ThinkingEffort>>>,
}

impl SilentProvider {
    fn new(silent_calls: usize, after_tool: bool) -> Self {
        Self {
            calls: std::sync::atomic::AtomicUsize::new(0),
            silent_calls,
            after_tool,
            efforts: std::sync::Mutex::new(Vec::new()),
        }
    }

    fn calls(&self) -> usize {
        self.calls.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[async_trait::async_trait]
impl ModelProvider for SilentProvider {
    fn name(&self) -> &'static str {
        "silent-test"
    }

    async fn health_check(&self) -> bool {
        true
    }

    async fn complete(&self, _: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        panic!("a silent stream must not switch to a buffered request")
    }

    async fn complete_streaming(
        &self,
        request: ModelRequest,
    ) -> Result<StreamEventStream, ReasonerError> {
        self.efforts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(request.thinking_effort);
        let call = self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if call >= self.silent_calls {
            return Ok(Box::pin(stream::iter(recovered_answer_events())));
        }
        let mut events = vec![
            Ok(StreamEvent::ContentBlockStart {
                index: 0,
                content_type: StreamContentType::Text,
            }),
            Ok(StreamEvent::TextDelta {
                text: "checking the review".into(),
            }),
            Ok(StreamEvent::ContentBlockStop { index: 0 }),
        ];
        if self.after_tool {
            events.extend(completed_write_tool_events());
        }
        Ok(Box::pin(stream::iter(events).chain(stream::pending())))
    }
}

async fn run(
    provider: &SilentProvider,
    config: AgentLoopConfig,
) -> (crate::types::AgentLoopResult, Vec<AgentLoopEvent>) {
    let (tx, rx) = mpsc::channel(1024);
    let result = AgentLoop::new(config)
        .run_with_events(
            provider,
            &NoOpExecutor,
            vec![Message::user("hello")],
            vec![],
            Some(tx),
            None,
        )
        .await
        .expect("errors carried by loop result");
    (result, collect_events(rx).await)
}

#[tokio::test(start_paused = true)]
#[allow(clippy::await_holding_lock)] // intentional: serializes retry config edits across awaits
async fn a_silent_stream_is_sent_again_within_seconds() {
    let _lock = STREAM_RETRY_ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _cfg = install_retry(8, 1_000, 2_000);
    let provider = SilentProvider::new(1, false);
    let started = tokio::time::Instant::now();
    let (result, events) = run(&provider, pump_config()).await;

    assert!(result.llm_error.is_none(), "{:?}", result.llm_error);
    assert_eq!(provider.calls(), 2);
    // 90 s of silence plus one short backoff, not a minute-long wait
    // for a new turn.
    assert!(started.elapsed() < std::time::Duration::from_secs(95));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentLoopEvent::Progress { stage, message: Some(m), .. }
            if stage == "model_retrying" && m.starts_with("The model stream went silent")
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        AgentLoopEvent::StreamReset { reason, .. } if reason.contains("stream event timeout")
    )));
    assert!(events
        .iter()
        .any(|e| matches!(e, AgentLoopEvent::TextDelta(t) if t == "recovered answer")));
}

#[tokio::test(start_paused = true)]
#[allow(clippy::await_holding_lock)] // intentional: serializes retry config edits across awaits
async fn a_stream_that_keeps_going_silent_ends_the_turn_after_two_retries() {
    let _lock = STREAM_RETRY_ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _cfg = install_retry(8, 1, 2);
    let provider = SilentProvider::new(usize::MAX, false);
    let (result, _) = run(&provider, pump_config()).await;

    assert_eq!(provider.calls(), 3, "the first call and two retries");
    assert!(
        result
            .llm_error
            .as_deref()
            .is_some_and(|e| e.contains("stream event timeout after 90000ms")),
        "{:?}",
        result.llm_error
    );
}

#[tokio::test(start_paused = true)]
#[allow(clippy::await_holding_lock)] // intentional: serializes retry config edits across awaits
async fn silence_after_a_completed_tool_call_is_not_sent_again() {
    let _lock = STREAM_RETRY_ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _cfg = install_retry(8, 1, 2);
    let provider = SilentProvider::new(usize::MAX, true);
    let (result, _) = run(&provider, pump_config()).await;

    assert_eq!(provider.calls(), 1);
    assert!(
        result
            .llm_error
            .as_deref()
            .is_some_and(|e| e.contains("stream event timeout")),
        "{:?}",
        result.llm_error
    );
}

/// One step below `effort`, as a retry after a long cut asks for.
fn one_lower(effort: ThinkingEffort) -> Option<ThinkingEffort> {
    match effort {
        ThinkingEffort::Max | ThinkingEffort::XHigh => Some(ThinkingEffort::High),
        ThinkingEffort::High => Some(ThinkingEffort::Medium),
        ThinkingEffort::Medium => Some(ThinkingEffort::Low),
        _ => None,
    }
}

#[tokio::test(start_paused = true)]
#[allow(clippy::await_holding_lock)] // intentional: serializes retry config edits across awaits
async fn a_retry_after_90_seconds_of_silence_thinks_one_step_less() {
    let _lock = STREAM_RETRY_ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let _cfg = install_retry(8, 1, 2);
    let provider = SilentProvider::new(1, false);
    let config = AgentLoopConfig {
        user_thinking_effort: Some(ThinkingEffort::High),
        ..AgentLoopConfig::for_agent("claude-sonnet-4-6")
    };
    let (result, _) = run(&provider, config).await;

    assert!(result.llm_error.is_none(), "{:?}", result.llm_error);
    let efforts = provider
        .efforts
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert_eq!(efforts.len(), 2);
    let first = efforts[0].expect("the first call asks for an effort");
    assert_eq!(efforts[1], one_lower(first), "{efforts:?}");
}
