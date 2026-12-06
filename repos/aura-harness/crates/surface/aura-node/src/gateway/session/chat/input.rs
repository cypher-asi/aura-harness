//! Text sent into an agent turn while it runs
//! ([`crate::protocol::InboundMessage::TurnInput`]). The turn's agent loop
//! takes it before its next model call, and what the model saw is
//! recorded with the turn, before its reply. Input that came as the turn
//! ended never reached the model, so neither the conversation nor the
//! record holds it: that is how its sender tells.

use super::turn::record_user_prompt;
use crate::gateway::session::Session;
use aura_agent::{took_input, AgentRunnerHandle, SessionId, UserInput};
use aura_agent_kernel::Kernel;
use aura_core_protocol::TurnInput;
use aura_core_types::PromptOrigin;
use aura_model::Message;
use tokio_util::sync::CancellationToken;
use tracing::info;

/// What an agent turn was sent while it ran.
pub(super) struct TurnInputs {
    handle: AgentRunnerHandle,
    /// Oldest first, each with who it is from as its sender said.
    sent: Vec<(String, Option<PromptOrigin>)>,
}

impl TurnInputs {
    /// Input for a turn that `cancel` stops.
    pub(super) fn new(cancel: &CancellationToken) -> Self {
        Self {
            handle: AgentRunnerHandle::new(SessionId::new_v4(), cancel.clone()),
            sent: Vec::new(),
        }
    }

    /// The handle the turn's agent loop takes its input from.
    pub(super) fn handle(&self) -> AgentRunnerHandle {
        self.handle.clone()
    }

    /// Send `input`, with who it is from, into the turn of `session`. A
    /// user's message ([`TurnInput::stop_commands`]) is urgent: it stops
    /// the turn's model call under way, so the turn reads it at once.
    /// Returns whether the turn took it.
    pub(super) async fn send(&mut self, input: TurnInput, session: &Session) -> bool {
        let TurnInput {
            content,
            origin,
            stop_commands: urgent,
        } = input;
        let origin: Option<PromptOrigin> = origin.map(Into::into);
        let message = UserInput::Message(content.clone());
        let sent = if urgent {
            self.handle.send_urgent_input(message).await
        } else {
            self.handle.send_user_input(message).await
        };
        if sent.is_err() {
            dropped(session);
            return false;
        }
        info!(session_id = %session.session_id, chars = content.len(), "Input sent into the running turn");
        self.sent.push((content, origin));
        true
    }

    /// Stop taking input, and record through the turn's `kernel` what of
    /// it the turn's conversation `messages` shows the model got.
    pub(super) async fn finish(
        &mut self,
        messages: &[Message],
        kernel: &Kernel,
        session: &Session,
    ) {
        self.handle.close();
        for (content, origin) in std::mem::take(&mut self.sent) {
            if took_input(messages, &content) {
                let prompt = aura_core_types::PromptPayload::new(content).from_origin(origin);
                // A failure is logged where it happens; the turn ends either way.
                let _ = record_user_prompt(kernel, session, &prompt).await;
            }
        }
    }
}

/// Say that input came for `session` with no agent turn to take it.
pub(super) fn dropped(session: &Session) {
    crate::inbound_console::ws_rejection_line(
        "framing",
        "turn_input_dropped",
        Some(&format!(
            "session={} no agent turn takes input",
            session.session_id
        )),
    );
}

/// Cut short the foreground commands the tool calls of `session`'s agent
/// run, after input asking so (a user's message) went into its turn: the
/// input is queued first, so the drain after the tool returns takes it.
/// Signalling runs `kill`, so it goes on a blocking thread.
pub(super) async fn interrupt_commands(session: &Session) {
    let hex = session.agent_id.to_hex();
    let stopped = tokio::task::spawn_blocking(move || aura_exec_tools::interrupt_commands(&hex))
        .await
        .unwrap_or(0);
    if stopped > 0 {
        info!(session_id = %session.session_id, stopped, "Cut short running commands for new input");
    }
}
