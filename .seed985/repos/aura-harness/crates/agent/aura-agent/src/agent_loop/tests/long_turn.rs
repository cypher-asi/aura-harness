//! A channel member's long turn: it crosses the compaction trigger, gets
//! compacted and carries on, and it runs past the old 300-call cap
//! without being told to wrap up or stop.
//!
//! The config is the one a cloud member's node builds since the hub asks
//! for no step limit (`max_turns: u32::MAX`): unlimited iterations and
//! per-task caps, the model's context window and the default trigger.

use super::*;
use aura_core_types::trace::{DecisionSource, HarnessDecision};

use crate::events::DebugEvent;
use crate::AgentLoopResult;

/// Answers summary (auxiliary) requests with a summary; otherwise calls
/// `run_command` `steps` times with distinct commands, then ends the turn
/// with "Done". Each call reports about the request's size as its input
/// tokens, as a provider would.
struct LongTurnProvider {
    steps: usize,
    calls: AtomicUsize,
    request_chars: Mutex<Vec<usize>>,
}

impl LongTurnProvider {
    fn new(steps: usize) -> Self {
        Self {
            steps,
            calls: AtomicUsize::new(0),
            request_chars: Mutex::new(Vec::new()),
        }
    }

    fn request_chars(&self) -> Vec<usize> {
        self.request_chars
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

#[async_trait::async_trait]
impl ModelProvider for LongTurnProvider {
    fn name(&self) -> &'static str {
        "long-turn"
    }

    async fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ReasonerError> {
        let trace = ProviderTrace::new("long-turn", 0);
        if request.metadata.kind == Some(ModelRequestKind::Auxiliary) {
            return Ok(ModelResponse::new(
                StopReason::EndTurn,
                Message::assistant("Summary: the earlier steps ran their commands."),
                Usage::new(1_000, 50),
                trace,
            ));
        }
        let chars = serde_json::to_string(&*request.messages).map_or(0, |json| json.len())
            + request.system.len();
        self.request_chars
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(chars);
        let usage = Usage::new(u64::try_from(chars / 4).unwrap_or(u64::MAX), 50);
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        if call >= self.steps {
            return Ok(ModelResponse::new(
                StopReason::EndTurn,
                Message::assistant("Done"),
                usage,
                trace,
            ));
        }
        let message = Message {
            role: aura_model::Role::Assistant,
            content: vec![ContentBlock::tool_use(
                format!("call_{call}"),
                "run_command",
                serde_json::json!({ "command": format!("batch {call}") }),
            )],
        };
        Ok(ModelResponse::new(
            StopReason::ToolUse,
            message,
            usage,
            trace,
        ))
    }

    async fn health_check(&self) -> bool {
        true
    }
}

/// Runs every command with `output` as its result.
struct OutputExecutor {
    output: String,
}

#[async_trait::async_trait]
impl AgentToolExecutor for OutputExecutor {
    async fn execute(&self, tool_calls: &[ToolCallInfo]) -> Vec<ToolCallResult> {
        tool_calls
            .iter()
            .map(|call| ToolCallResult::success(call.id.clone(), self.output.clone()))
            .collect()
    }
}

/// The loop config of a cloud member's turn.
fn member_config() -> AgentLoopConfig {
    AgentLoopConfig {
        max_iterations: usize::MAX,
        max_turns_per_task: u32::MAX,
        max_iterations_per_task: u32::MAX,
        max_context_tokens: Some(200_000),
        system_prompt: "member".to_string(),
        ..AgentLoopConfig::for_agent("claude-test-model")
    }
}

/// The turn's warnings and decisions.
struct Seen {
    warnings: Vec<String>,
    decisions: Vec<HarnessDecision>,
}

async fn run_member_turn(provider: &LongTurnProvider, output: String) -> (AgentLoopResult, Seen) {
    let (tx, mut rx) = mpsc::channel::<AgentLoopEvent>(1_000_000);
    let agent = AgentLoop::new(member_config());
    let tools = vec![ToolDefinition::new(
        "run_command",
        "Run a command",
        serde_json::json!({"type": "object"}),
    )];
    let result = agent
        .run_with_events(
            provider,
            &OutputExecutor { output },
            vec![Message::user("Do every batch of the task.")],
            tools,
            Some(tx),
            None,
        )
        .await
        .expect("the turn runs");
    let mut seen = Seen {
        warnings: Vec::new(),
        decisions: Vec::new(),
    };
    while let Ok(event) = rx.try_recv() {
        match event {
            AgentLoopEvent::Warning(warning) => seen.warnings.push(warning),
            AgentLoopEvent::Debug(DebugEvent::Decision { decision, .. }) => {
                seen.decisions.push(*decision);
            }
            _ => {}
        }
    }
    (result, seen)
}

fn assert_no_budget_notice(result: &AgentLoopResult, seen: &Seen) {
    assert!(!result.budget_exhausted, "the turn hit no budget");
    for warning in &seen.warnings {
        let lower = warning.to_lowercase();
        assert!(
            !lower.contains("budget") && !lower.contains("iteration limit"),
            "a member got a budget notice: {warning}"
        );
    }
    assert!(
        !seen
            .decisions
            .iter()
            .any(|decision| decision.source == DecisionSource::Budget),
        "no budget warning or stop is decided for a member"
    );
}

#[tokio::test]
async fn a_member_turn_compacts_past_the_trigger_and_carries_on() {
    let steps = 40;
    let provider = LongTurnProvider::new(steps);
    // About 6k tokens a step: the context passes 70% of the window
    // partway through.
    let (result, seen) = run_member_turn(&provider, "x".repeat(24_000)).await;

    assert!(
        seen.decisions
            .iter()
            .any(|decision| decision.source == DecisionSource::Compaction),
        "crossing the trigger compacts the context"
    );
    let sizes = provider.request_chars();
    let drop_at = sizes
        .windows(2)
        .position(|pair| pair[1] < pair[0] / 2)
        .unwrap_or_else(|| panic!("no request after a compaction is much smaller: {sizes:?}"));
    assert!(
        sizes.len() - (drop_at + 2) >= 5,
        "the turn keeps working well after the compaction: {sizes:?}"
    );
    assert_eq!(
        provider.calls.load(Ordering::SeqCst),
        steps + 1,
        "every step ran, then the turn ended"
    );
    assert!(result.total_text.contains("Done"), "{}", result.total_text);
    assert_no_budget_notice(&result, &seen);
}

#[tokio::test]
async fn a_member_turn_runs_past_300_calls_without_budget_notices() {
    let steps = aura_core_types::MAX_TURNS as usize + 20;
    let provider = LongTurnProvider::new(steps);
    let (result, seen) = run_member_turn(&provider, "ok".to_string()).await;

    assert_eq!(provider.calls.load(Ordering::SeqCst), steps + 1);
    assert_eq!(result.iterations, steps + 1);
    assert!(result.total_text.contains("Done"), "{}", result.total_text);
    assert_no_budget_notice(&result, &seen);
}
