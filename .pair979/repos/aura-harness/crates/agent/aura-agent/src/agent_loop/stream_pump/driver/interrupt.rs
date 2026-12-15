//! A model call stopped by urgent input (a message of the user): what of
//! it the turn keeps, so the loop reads the message next instead of
//! waiting for the call to finish ([`super::super::urgent_input`]).
//!
//! The pump only races urgent input while the model streams, before any
//! tool ran: tool futures are polled in the drain, after the stream. So
//! a stopped call has side effects nowhere, and its finished blocks are
//! kept as they are: text and thinking it closed, and each tool call it
//! finished writing, paired with an `[INTERRUPTED]` result saying it never
//! ran. The block it was still writing is dropped.

use crate::events::AgentLoopEvent;
use crate::types::{ToolCallInfo, ToolCallResult};

use super::super::synthesize::synthesize_response;
use super::super::{emit_event, StreamPumpCtx, StreamPumpOutcome};
use super::StreamDrive;

/// Why the chat's streamed reply ends early.
const INTERRUPT_REASON: &str = "Stopped to read your message";

/// What the model is told about a tool call it wrote but that never ran.
const INTERRUPTED_CONTENT: &str = "[INTERRUPTED] Not run: a new message from the user arrived \
     before this call started. Read the message and answer it first; call the tool again only \
     if you still need it.";

impl StreamDrive<'_> {
    /// The outcome of a call that urgent input stopped mid-stream.
    pub(super) fn stopped_for_input(&self, model_name: &str) -> StreamPumpOutcome {
        announce(self.ctx, self.text_bytes, self.thinking_bytes);
        if self.tool_calls_seen.is_empty() && self.text_chunks.is_empty() {
            return StreamPumpOutcome::Interrupted;
        }
        let response = synthesize_response(
            &self.text_chunks,
            &self.thinking_chunks,
            &self.tool_calls_seen,
            self.end_turn,
            None,
            &self.usage,
            model_name,
        );
        let tool_results = self
            .tool_calls_seen
            .iter()
            .map(|call| (call.clone(), interrupted_result(call)))
            .collect();
        StreamPumpOutcome::Completed {
            response: Box::new(response),
            tool_results,
        }
    }
}

/// The outcome of a call that urgent input stopped before its stream
/// opened or while it waited to retry.
pub(in crate::agent_loop::stream_pump) fn stopped_before_output(
    ctx: StreamPumpCtx<'_>,
) -> StreamPumpOutcome {
    announce(ctx, 0, 0);
    StreamPumpOutcome::Interrupted
}

/// Tell the client the reply it streamed stops here.
fn announce(ctx: StreamPumpCtx<'_>, text_bytes: usize, thinking_bytes: usize) {
    tracing::info!("Stopping the model call to read urgent input");
    emit_event(
        ctx.event_tx,
        AgentLoopEvent::StreamReset {
            reason: INTERRUPT_REASON.to_string(),
            text_bytes,
            thinking_bytes,
        },
    );
}

fn interrupted_result(call: &ToolCallInfo) -> ToolCallResult {
    ToolCallResult {
        tool_use_id: call.id.clone(),
        content: INTERRUPTED_CONTENT.to_string(),
        is_error: true,
        kind: aura_core_types::ToolResultKind::AgentError,
        stop_loop: false,
        image: None,
        file_changes: Vec::new(),
    }
}
