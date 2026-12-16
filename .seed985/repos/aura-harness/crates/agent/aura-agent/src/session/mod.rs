//! Session-scoped subsystems (Layer E.2).
//!
//! A *session* is the long-lived container around one or more `Task`s
//! that an `AgentRunner` drives. E.2 introduced the first session-
//! scoped subsystem — the [`InputQueue`] — which lets the user steer
//! the agent mid-task without aborting the conversation. Phase 7
//! deleted the placeholder `GoalRuntime` out-of-loop continuation
//! driver (E.4) after the May 2026 codex-parity sweep left
//! `handle_event` as a no-op with no consumer; the loop now trusts
//! the model's `EndTurn` stop reason and the session-scoped
//! [`InputQueue::has_pending`] probe as the only termination signals.
//!
//! ## Invariants enforced here
//!
//! - [`SessionId`] is a [`Uuid`] newtype (Rule 5.1) so error contexts
//!   never accept a raw string / `Uuid` by accident.
//! - All public types in this module carry `///` docs (Rule 3.3).
//! - The [`InputQueue`] is `pub(crate)`: external callers reach it
//!   only via [`AgentRunnerHandle`] (Rule 3.1). The [`Session`] type
//!   itself is also `pub(crate)` — callers build one via
//!   [`Session::new`] and pass it through
//!   [`crate::AgentLoop::run_with_session`].
//!
//! ## Failure modes
//!
//! - [`InputQueue::push`](input_queue::InputQueue::push) returns
//!   [`crate::AgentError::InputQueueClosed`] when the queue has been
//!   closed (e.g. the parent task has finished and the handle was
//!   shut down). This mirrors codex's `input_queue` behaviour on
//!   session teardown: silent drops would surface as ghost
//!   continuations later.
//! - [`UserInput::Cancel`] is the in-band cancellation signal: pushing
//!   one also fires the wrapped [`CancellationToken`] so the active
//!   turn unwinds via the same path as an external Ctrl-C (Rule 6.3).

pub(crate) mod input_queue;

use std::sync::Arc;

use aura_model::{ContentBlock, Message, Role};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

pub use input_queue::{AgentRunnerHandle, UserInput};

pub(crate) use input_queue::InputQueue;

/// Newtype around [`Uuid`] identifying one in-flight agent session.
///
/// Generated per session (typically one per chat / per task-runner
/// instantiation) and threaded through the [`InputQueue`] so any
/// error originating from queue operations can attribute itself to
/// the session that produced it (Rule 4.3, Rule 5.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionId(pub Uuid);

impl SessionId {
    /// Mint a fresh v4 session identifier.
    #[must_use]
    pub fn new_v4() -> Self {
        Self(Uuid::new_v4())
    }
}

impl Default for SessionId {
    fn default() -> Self {
        Self::new_v4()
    }
}

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

/// One agent session: owns the [`InputQueue`] for the lifetime of
/// one or more tasks.
///
/// `Session` itself is `pub(crate)` (Rule 3.1): external callers
/// build it via [`Session::new`] from outside the crate by way of the
/// new agent-runner-side instantiation path
/// (`agent_runner::execute_task`), then hand it to
/// [`crate::AgentLoop::run_with_session`]. The public surface stays
/// shaped around [`AgentRunnerHandle`].
pub(crate) struct Session {
    /// Stable session identifier (Rule 5.1).
    pub(crate) id: SessionId,
    /// Mid-task user steering buffer. Shared with
    /// [`AgentRunnerHandle`] clones.
    pub(crate) input_queue: Arc<InputQueue>,
}

impl Session {
    /// Construct a fresh session.
    ///
    /// Codex parity: the loop no longer tracks continuation budgets,
    /// so this no longer takes a `max_continuation_turns` parameter.
    pub(crate) fn new(id: SessionId, cancellation: CancellationToken) -> Self {
        let input_queue = InputQueue::new(id, cancellation);
        Self { id, input_queue }
    }

    /// Construct a session that shares the [`InputQueue`] backing
    /// the supplied [`AgentRunnerHandle`].
    ///
    /// Used by [`crate::AgentLoop::run_with_session`] so a single
    /// session can be built from a caller-supplied handle without
    /// re-creating the underlying queue (which would split user
    /// inputs across two FIFOs). The queue keeps its own cancellation
    /// token.
    pub(crate) fn from_handle(handle: &AgentRunnerHandle) -> Self {
        let input_queue = handle.queue();
        let id = input_queue.session_id();
        Self { id, input_queue }
    }
}

/// Whether the conversation `messages` shows the model got `input`, sent
/// into a turn as a [`UserInput::Message`]: a user message's text holds
/// it. Input sent as the turn ended may never have reached the model.
#[must_use]
pub fn took_input(messages: &[Message], input: &str) -> bool {
    messages
        .iter()
        .filter(|message| message.role == Role::User)
        .flat_map(|message| message.content.iter())
        .any(|block| matches!(block, ContentBlock::Text { text } if text.contains(input)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_user_message_s_text_counts_as_taken() {
        let messages = vec![
            Message::user("task"),
            Message::assistant("Harness notice:\nlate"),
            Message::user("tool result\n\nHarness notice:\nseen"),
        ];
        assert!(took_input(&messages, "Harness notice:\nseen"));
        assert!(
            !took_input(&messages, "Harness notice:\nlate"),
            "the model's own text is not input it took"
        );
        assert!(!took_input(&messages, "Harness notice:\nnever sent"));
    }
}
