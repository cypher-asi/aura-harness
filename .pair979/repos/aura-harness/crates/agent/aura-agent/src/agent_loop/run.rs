//! [`AgentLoop`] driver and its public `run*` entry points.
//!
//! Carved out of `agent_loop/mod.rs` during the Phase 3 god-module
//! split. The `LoopState` mutation surface lives in [`super::state`];
//! the stop-reason dispatch + summary-compaction tail lives in
//! [`super::stop_reason`]; this file owns the `run_inner` /
//! `retry_after_context_overflow` orchestration and the synchronous
//! cancellation probe.
//!
//! Phase 8 collapsed the previous 8-parameter `run_with_session` /
//! `run_inner` signatures into a single [`super::cx::RunCtx`] that
//! threads the per-run service borrows down to [`super::task::run_task`]
//! and beyond.

use std::sync::Arc;
use std::time::Instant;

use aura_model::{Message, ModelProvider, ToolDefinition};
use aura_plugin_hooks::HookEvent;
use chrono::Utc;
use tokio::sync::mpsc::Sender;
use tokio_util::sync::CancellationToken;

use crate::events::{AgentLoopEvent, DebugEvent};
use crate::types::{AgentLoopResult, AgentToolExecutor};

use super::config::AgentLoopConfig;
use super::cx::{RunCtx, RunOptions};
use super::{task, AgentLoop};

impl AgentLoop {
    /// Create a new agent loop with the given configuration.
    #[must_use]
    pub const fn new(config: AgentLoopConfig) -> Self {
        Self { config }
    }

    /// Update the auth token for subsequent model requests.
    pub fn set_auth_token(&mut self, token: Option<String>) {
        self.config.auth_token = token;
    }

    /// Get a mutable reference to the config for external injection.
    pub fn config_mut(&mut self) -> &mut AgentLoopConfig {
        &mut self.config
    }

    /// Run the agent loop with the given provider, executor, and initial messages.
    ///
    /// Backward-compatible entry point that delegates to
    /// [`run_with_events`](Self::run_with_events) with no event channel
    /// or cancellation token.
    ///
    /// # Errors
    ///
    /// Returns error if a model call or tool execution fails fatally.
    pub async fn run(
        &self,
        provider: &dyn ModelProvider,
        executor: &dyn AgentToolExecutor,
        messages: Vec<Message>,
        tools: Vec<ToolDefinition>,
    ) -> Result<AgentLoopResult, crate::AgentError> {
        self.run_with_events(provider, executor, messages, tools, None, None)
            .await
    }

    /// Run the agent loop with streaming events and cancellation support.
    ///
    /// When `event_tx` is `Some`, model calls use streaming and emit
    /// real-time [`AgentLoopEvent`]s through the channel. When `None`, the
    /// loop uses non-streaming `provider.complete()`.
    ///
    /// When `cancellation_token` is `Some`, the loop checks for cancellation
    /// at the start of each iteration and during streaming.
    ///
    /// A per-run tool cache avoids re-executing read-only tools with identical
    /// arguments. The cache is invalidated when any write tool succeeds.
    ///
    /// # Errors
    ///
    /// Returns error if a model call or tool execution fails fatally.
    pub async fn run_with_events(
        &self,
        provider: &dyn ModelProvider,
        executor: &dyn AgentToolExecutor,
        messages: Vec<Message>,
        tools: Vec<ToolDefinition>,
        event_tx: Option<Sender<AgentLoopEvent>>,
        cancellation_token: Option<CancellationToken>,
    ) -> Result<AgentLoopResult, crate::AgentError> {
        self.run_with_session(
            provider,
            executor,
            messages,
            tools,
            RunOptions {
                event_tx,
                cancellation_token,
                handle: None,
            },
        )
        .await
    }

    /// Run the agent loop with an optional session-scoped
    /// [`AgentRunnerHandle`](crate::AgentRunnerHandle) for mid-task
    /// user steering (Layer E.2).
    ///
    /// When `handle` is `Some`, the task shell loops on the wrapped
    /// queue's `has_pending()` flag after each turn so that user
    /// inputs delivered via
    /// [`AgentRunnerHandle::send_user_input`](crate::AgentRunnerHandle::send_user_input)
    /// keep the agent responsive without aborting the conversation.
    /// The handle is taken by reference because the caller typically
    /// keeps a long-lived clone for the UI / RPC thread that issues
    /// the steering inputs. When `None`, behaviour collapses to
    /// [`Self::run_with_events`] (single-turn-per-task semantic from
    /// E.1).
    ///
    /// Phase 8 collapsed the previous 7-borrow signature on the
    /// internal `run_inner` helper into a single [`RunCtx`] that
    /// threads through the entire `task → turn → sampling` topology
    /// without a `too_many_arguments` allow.
    ///
    /// # Errors
    ///
    /// Returns error if a model call or tool execution fails
    /// fatally, or if the per-task `max_turns_per_task` /
    /// `max_iterations_per_task` ceilings trip.
    pub async fn run_with_session(
        &self,
        provider: &dyn ModelProvider,
        executor: &dyn AgentToolExecutor,
        mut messages: Vec<Message>,
        tools: Vec<ToolDefinition>,
        options: RunOptions<'_>,
    ) -> Result<AgentLoopResult, crate::AgentError> {
        let RunOptions {
            event_tx,
            cancellation_token,
            handle,
        } = options;
        if let Some(llm_error) = self.fire_user_prompt_submit(&mut messages) {
            return Ok(self.prompt_blocked_result(messages, llm_error));
        }
        let started_at = Instant::now();
        // ALWAYS instantiate an internal [`Session`] so the agent
        // loop has a unified handle to the `InputQueue` regardless
        // of whether the caller supplied an [`AgentRunnerHandle`].
        // When `handle` is `Some`, the new session shares the
        // handle's backing queue (and session id); when `None`, we
        // mint a fresh session id + queue paired with either the
        // supplied `cancellation_token` or a freshly created one so
        // in-band cancel + external cancel still share a signal.
        let cancellation = cancellation_token.clone().unwrap_or_default();
        let session = match handle {
            Some(h) => crate::session::Session::from_handle(h),
            None => crate::session::Session::new(
                crate::session::SessionId::new_v4(),
                cancellation.clone(),
            ),
        };
        let session = Arc::new(session);
        let observer = retry_observer(event_tx.as_ref());

        let ctx = RunCtx {
            agent: self,
            provider,
            executor,
            event_tx: event_tx.as_ref(),
            cancellation_token: cancellation_token.as_ref(),
            session: session.as_ref(),
        };
        let fut = self.run_inner(&ctx, messages, tools);
        let result = match observer {
            Some(obs) => aura_model::DEBUG_RETRY_OBSERVER.scope(obs, fut).await,
            None => fut.await,
        };
        if let Ok(ref agent_result) = result {
            self.fire_stop(agent_result, started_at);
        }
        result
    }

    /// Phase 8: fire UserPromptSubmit hook for the most recent
    /// user message in the input history. Handlers may return
    /// `Replace { new_value }` to mutate the prompt before it
    /// enters the model context, or `Block { reason }` to drop
    /// the turn entirely. The `is_empty(event)` short-circuit
    /// guarantees zero overhead when no plugins are enabled.
    ///
    /// Returns the `llm_error` text when the hook blocked the prompt.
    fn fire_user_prompt_submit(&self, messages: &mut [Message]) -> Option<String> {
        let host = self.config.plugin_hooks.as_ref()?;
        if host.is_empty(HookEvent::UserPromptSubmit) {
            return None;
        }
        let idx = messages
            .iter()
            .rposition(|m| matches!(m.role, aura_model::Role::User))?;
        let prompt_text = messages[idx].text_content();
        let outcome = host.fire_user_prompt_submit(&prompt_text, Utc::now().to_rfc3339());
        match &outcome.decision {
            aura_plugin_hooks::HookOutcome::Replace { new_value } => {
                messages[idx] = aura_model::Message::user(new_value);
                None
            }
            aura_plugin_hooks::HookOutcome::Block { reason } => {
                tracing::info!(
                    hook_reason = %reason,
                    "UserPromptSubmit hook blocked prompt; returning empty result"
                );
                Some(format!("prompt blocked by plugin hook: {reason}"))
            }
            _ => None,
        }
    }

    /// The empty result returned when the UserPromptSubmit hook blocks the prompt.
    fn prompt_blocked_result(&self, messages: Vec<Message>, llm_error: String) -> AgentLoopResult {
        AgentLoopResult {
            output_truncated: false,
            task_done_completed: false,
            timed_out: false,
            budget_exhausted: false,
            insufficient_credits: false,
            limit_reached: false,
            stalled: false,
            llm_error: Some(llm_error),
            llm_unavailable: false,
            total_text: String::new(),
            final_text: String::new(),
            total_thinking: String::new(),
            total_input_tokens: 0,
            total_output_tokens: 0,
            total_cache_creation_input_tokens: 0,
            total_cache_read_input_tokens: 0,
            estimated_context_tokens: 0,
            context_breakdown: Default::default(),
            context_contents: Default::default(),
            file_changes: Vec::new(),
            iterations: 0,
            messages,
            todos: self.config.initial_todos.clone(),
            summary_compactions: 0,
        }
    }

    /// Phase 8: fire `Stop` when the agent loop completes
    /// *cleanly* (i.e. `Ok(_)`). The hook is observer-only —
    /// its outcome cannot mutate the result. Errors and
    /// cancellations bypass the hook (those are not natural
    /// stops). The `is_empty(event)` short-circuit guarantees
    /// zero overhead when no plugins are enabled.
    fn fire_stop(&self, agent_result: &AgentLoopResult, started_at: Instant) {
        if let Some(host) = self.config.plugin_hooks.as_ref() {
            if !host.is_empty(HookEvent::Stop) {
                let duration_ms =
                    u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
                host.fire_stop(
                    u32::try_from(agent_result.iterations).unwrap_or(u32::MAX),
                    agent_result.total_input_tokens,
                    agent_result.total_output_tokens,
                    duration_ms,
                );
            }
        }
    }

    async fn run_inner(
        &self,
        ctx: &RunCtx<'_>,
        messages: Vec<Message>,
        tools: Vec<ToolDefinition>,
    ) -> Result<AgentLoopResult, crate::AgentError> {
        // Layer E.1 + E.2 + E.4: delegate to the nested task → turn →
        // sampling topology. The session carries the input queue and
        // the goal runtime; the latter is consulted by
        // [`super::turn::run_turn_stop_hooks`] to drive the codex-parity
        // continuation logic. See `agent_loop/turn.rs`'s module-level
        // docs for the topology diagram.
        task::run_task(ctx, messages, tools).await
    }
}

/// Layer E.1 helper retained as a free function (rather than a
/// `Option::is_some_and` call at each site) so that
/// [`super::sampling::run_sampling_request`], [`super::turn::run_turn`],
/// and the pre-E.1 entry points all share one branch-free probe.
pub(crate) fn is_cancelled(token: Option<&CancellationToken>) -> bool {
    token.is_some_and(CancellationToken::is_cancelled)
}

/// Route provider-level `debug.retry` observations back into the
/// `event_tx` channel by installing a task-local observer for
/// the duration of this turn. The observer forwards through the
/// same channel as UI events so downstream consumers see all
/// `debug.*` frames inline with the streaming text, and a
/// `model_retrying` progress line saying what the provider waits out.
fn retry_observer(event_tx: Option<&Sender<AgentLoopEvent>>) -> Option<aura_model::RetryObserver> {
    event_tx.map(|tx| {
        let tx = tx.clone();
        Arc::new(move |info: aura_model::RetryInfo| {
            if let Some(notice) = &info.plan_fallback {
                send_notice(&tx, aura_model::plan_fallback::PLAN_FALLBACK_STAGE, notice);
                return;
            }
            if let Some(notice) = &info.plan_switch {
                send_notice(&tx, aura_model::plan_pool::PLAN_SWITCH_STAGE, notice);
                return;
            }
            let progress = AgentLoopEvent::Progress {
                stage: "model_retrying".to_string(),
                tool_name: None,
                elapsed_ms: None,
                message: Some(info.progress_message()),
            };
            let debug = AgentLoopEvent::Debug(DebugEvent::Retry {
                timestamp: Utc::now(),
                reason: info.reason,
                attempt: info.attempt,
                wait_ms: info.wait_ms,
                provider: Some(info.provider),
                model: Some(info.model),
                task_id: None,
            });
            for event in [progress, debug] {
                if let Err(e) = tx.try_send(event) {
                    tracing::warn!("retry event channel full or closed: {e}");
                }
            }
        }) as aura_model::RetryObserver
    })
}

/// Tell the turn's events that a call ran on its plan's zOS twin or went
/// back to the plan ([`PLAN_FALLBACK_STAGE`]), or ran on another of the
/// plan's accounts ([`PLAN_SWITCH_STAGE`]): a `stage` progress frame with
/// the notice as JSON, which nothing waits out.
///
/// [`PLAN_FALLBACK_STAGE`]: aura_model::plan_fallback::PLAN_FALLBACK_STAGE
/// [`PLAN_SWITCH_STAGE`]: aura_model::plan_pool::PLAN_SWITCH_STAGE
fn send_notice(tx: &Sender<AgentLoopEvent>, stage: &str, notice: &impl serde::Serialize) {
    let message = match serde_json::to_string(notice) {
        Ok(json) => json,
        Err(e) => {
            tracing::warn!(error = %e, stage, "Unwritable plan notice");
            return;
        }
    };
    let progress = AgentLoopEvent::Progress {
        stage: stage.to_string(),
        tool_name: None,
        elapsed_ms: None,
        message: Some(message),
    };
    if let Err(e) = tx.try_send(progress) {
        tracing::warn!(stage, "plan notice event channel full or closed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_call_on_the_zos_twin_is_a_plan_fallback_frame_not_a_retry() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        let observer = retry_observer(Some(&tx)).expect("an observer for a turn with events");
        let notice = aura_model::PlanFallbackNotice {
            model: "claude/claude-opus-4-7".to_string(),
            twin: "aura-claude-opus-4-7".to_string(),
            until: 42,
            restored: false,
        };
        observer(aura_model::RetryInfo {
            reason: aura_model::plan_fallback::REASON_FALLBACK.to_string(),
            attempt: 1,
            wait_ms: 0,
            provider: "aura-gateway".to_string(),
            model: notice.twin.clone(),
            status: None,
            message: None,
            plan_fallback: Some(notice.clone()),
            plan_switch: None,
        });
        match rx.try_recv() {
            Ok(AgentLoopEvent::Progress { stage, message, .. }) => {
                assert_eq!(stage, crate::events::PROGRESS_PLAN_FALLBACK);
                let sent: aura_model::PlanFallbackNotice =
                    serde_json::from_str(&message.unwrap()).unwrap();
                assert_eq!(sent, notice);
            }
            other => panic!("expected the plan fallback frame, got {other:?}"),
        }
        assert!(rx.try_recv().is_err(), "no retry line, no debug retry");
    }

    #[test]
    fn a_call_on_another_account_is_a_plan_switch_frame_not_a_retry() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        let observer = retry_observer(Some(&tx)).expect("an observer for a turn with events");
        let notice = aura_model::PlanSwitchNotice {
            plan: aura_model::Plan::Claude,
            from: "a@x.com".to_string(),
            to: "b@x.com".to_string(),
            reason: aura_model::plan_pool::SwitchReason::Limit,
            window: Some("7d".to_string()),
            until: Some(42),
        };
        observer(aura_model::RetryInfo {
            reason: aura_model::plan_pool::REASON_SWITCH.to_string(),
            attempt: 1,
            wait_ms: 0,
            provider: "anthropic".to_string(),
            model: "claude/claude-opus-4-7".to_string(),
            status: None,
            message: None,
            plan_fallback: None,
            plan_switch: Some(notice.clone()),
        });
        match rx.try_recv() {
            Ok(AgentLoopEvent::Progress { stage, message, .. }) => {
                assert_eq!(stage, crate::events::PROGRESS_PLAN_SWITCH);
                let sent: aura_model::PlanSwitchNotice =
                    serde_json::from_str(&message.unwrap()).unwrap();
                assert_eq!(sent, notice);
            }
            other => panic!("expected the plan switch frame, got {other:?}"),
        }
        assert!(rx.try_recv().is_err(), "no retry line, no debug retry");
    }

    #[test]
    fn a_provider_retry_shows_what_it_waits_out() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(4);
        let observer = retry_observer(Some(&tx)).expect("an observer for a turn with events");
        observer(aura_model::RetryInfo {
            reason: "overloaded_529".to_string(),
            attempt: 4,
            wait_ms: 8_000,
            provider: "anthropic".to_string(),
            model: "claude-opus-4-6".to_string(),
            status: Some(529),
            message: Some("Overloaded".to_string()),
            plan_fallback: None,
            plan_switch: None,
        });
        match rx.try_recv() {
            Ok(AgentLoopEvent::Progress { stage, message, .. }) => {
                assert_eq!(stage, "model_retrying");
                assert_eq!(
                    message.as_deref(),
                    Some("Retrying in 8s after a 529 overload (attempt 4)")
                );
            }
            other => panic!("expected the retry's progress line, got {other:?}"),
        }
        assert!(matches!(
            rx.try_recv(),
            Ok(AgentLoopEvent::Debug(DebugEvent::Retry { attempt: 4, .. }))
        ));
    }
}
