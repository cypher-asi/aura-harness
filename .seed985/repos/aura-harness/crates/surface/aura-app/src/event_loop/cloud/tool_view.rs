//! How a cloud turn's chat shows a tool call, and what it adds to a
//! failed turn's error.

use super::*;

/// Show a tool call's start, input or result.
pub(super) async fn show_tool(ui: &AgentUi, event: RemoteEvent) {
    match event {
        RemoteEvent::ToolStart { id, name } => {
            ui.send(UiCommand::ShowTool(ToolData {
                id,
                name,
                args: String::new(),
            }))
            .await;
        }
        RemoteEvent::ToolInput { id, input } => {
            ui.send(UiCommand::UpdateToolArgs { id, args: input }).await;
        }
        RemoteEvent::ToolOutput { id, chunk } => {
            ui.send(UiCommand::ToolOutput { id, chunk }).await;
        }
        RemoteEvent::ToolResult {
            id,
            result,
            is_error,
        } => {
            ui.send(UiCommand::CompleteTool {
                id,
                result,
                success: !is_error,
            })
            .await;
        }
        _ => {}
    }
}

/// What to add to a failed turn's error: a refused plan token needs a
/// new sign-in here, and a spent limit another model or a wait.
pub(super) fn failure_hint(err: &str) -> &'static str {
    let lower = err.to_ascii_lowercase();
    if lower.contains("401") || lower.contains("unauthorized") {
        " The plan refused the machine's token: check the plan is linked here \
         (`/login <plan>`); the machine picks up a new sign-in within two minutes."
    } else if crate::event_loop::recover::names_a_spent_limit(&lower) {
        " Pick another model with /model, or wait for the limit to reset."
    } else {
        ""
    }
}
