//! What a node's turn stream frames show a hub's chat
//! ([`map_outbound`]).

use aura_core_protocol::{OutboundMessage, ProgressMsg};

use super::turn::RemoteEvent;

/// What a node's stream frame shows, if anything.
#[must_use]
pub fn map_outbound(message: OutboundMessage) -> Option<RemoteEvent> {
    Some(match message {
        OutboundMessage::TextDelta(delta) => RemoteEvent::Text(delta.text),
        OutboundMessage::ThinkingDelta(delta) => RemoteEvent::Thinking(delta.thinking),
        OutboundMessage::ToolUseStart(start) => RemoteEvent::ToolStart {
            id: start.id,
            name: start.name,
        },
        OutboundMessage::ToolCallSnapshot(snapshot) => RemoteEvent::ToolInput {
            id: snapshot.id,
            input: snapshot.input.to_string(),
        },
        OutboundMessage::ToolOutput(output) => RemoteEvent::ToolOutput {
            id: output.id,
            chunk: output.chunk,
        },
        OutboundMessage::ToolResult(result) => RemoteEvent::ToolResult {
            id: result.tool_use_id.unwrap_or_default(),
            result: result.result,
            is_error: result.is_error,
        },
        OutboundMessage::AssistantMessageEnd(end) => RemoteEvent::Done(Box::new(end.usage)),
        OutboundMessage::ChatTitle(title) => RemoteEvent::Title(title.title),
        OutboundMessage::IterationComplete(_) => RemoteEvent::ModelCallEnd,
        OutboundMessage::Error(err) if !err.recoverable => RemoteEvent::Failed(err.message),
        OutboundMessage::Error(err) => RemoteEvent::Warning(err.message),
        OutboundMessage::Progress(progress) => return map_progress(progress),
        _ => return None,
    })
}

/// What a progress frame shows, if anything.
fn map_progress(progress: ProgressMsg) -> Option<RemoteEvent> {
    let message = progress.message?;
    Some(match progress.stage.as_str() {
        // What the model's provider waits out before it tries again.
        "model_retrying" => RemoteEvent::Status(message),
        aura_agent::PROGRESS_PLAN_FALLBACK => {
            RemoteEvent::PlanFallback(serde_json::from_str(&message).ok()?)
        }
        // A call another of the plan's accounts served.
        aura_agent::PROGRESS_PLAN_SWITCH => {
            let notice: aura_agent::PlanSwitchNotice = serde_json::from_str(&message).ok()?;
            let text = notice.chat_text(aura_core_types::time::now_ms() / 1000);
            if notice.warns() {
                RemoteEvent::Warning(text)
            } else {
                RemoteEvent::Status(text)
            }
        }
        // The agent's todo list as it stands after a change: the whole
        // list, so the latest one is all that counts.
        aura_agent::PROGRESS_TODOS_UPDATED => {
            RemoteEvent::Todos(serde_json::from_str(&message).ok()?)
        }
        // What a model call of the turn used.
        aura_agent::PROGRESS_MODEL_CALL => {
            RemoteEvent::ModelCall(serde_json::from_str(&message).ok()?)
        }
        _ => return None,
    })
}
