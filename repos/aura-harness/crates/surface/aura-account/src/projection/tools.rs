//! Live tool events update their own row even when several tools run concurrently.
use super::*;
#[allow(clippy::too_many_lines)] // Match each live update to the same identified tool call.
pub(super) fn apply(chat: &mut Conversation, command: UiCommand) -> bool {
    let id = match &command {
        UiCommand::ShowTool(tool) => {
            start(chat, tool);
            return true;
        }
        UiCommand::UpdateToolArgs { id, .. }
        | UiCommand::ToolPolicy { id, .. }
        | UiCommand::CompleteTool { id, .. }
        | UiCommand::ToolOutput { id, .. }
        | UiCommand::ToolDiff { id, .. } => id,
        _ => return false,
    };
    for row in chat.messages.iter_mut().rev() {
        let Some(ActivityData::Tool {
            id: stored,
            args,
            result,
            policy,
            is_error,
            ..
        }) = row.detail.as_mut().and_then(|m| m.activity.as_mut())
        else {
            continue;
        };
        if stored != id {
            continue;
        }
        match command {
            UiCommand::UpdateToolArgs { args: next, .. } => {
                row.text.clone_from(&next);
                *args = next;
            }
            UiCommand::ToolPolicy { decision, .. } => *policy = Some(decision),
            UiCommand::ToolOutput { chunk, .. } => row.text.push_str(&chunk),
            UiCommand::ToolDiff { diff, .. } => {
                row.text.push('\n');
                row.text.push_str(&diff);
            }
            UiCommand::CompleteTool {
                result: output,
                success,
                ..
            } => {
                row.text.clone_from(&output);
                *result = Some(output);
                *is_error = !success;
            }
            _ => unreachable!(),
        }
        return true;
    }
    // A client can attach to a running call after its start.
    if let UiCommand::CompleteTool { result, .. } = command {
        chat.messages.push(Message {
            author: "Tool result".into(),
            text: result,
            detail: None,
            at_ms: None,
        });
        return true;
    }
    false
}

fn start(chat: &mut Conversation, tool: &aura_ui::events::ToolData) {
    let mut row = MessageData::new(MessageRole::Assistant, "");
    row.activity = Some(ActivityData::Tool {
        id: tool.id.clone(),
        name: tool.name.clone(),
        args: tool.args.clone(),
        result: None,
        is_error: false,
        duration_ms: None,
        policy: None,
    });
    if let Some(row) = message(row) {
        chat.messages.push(row);
    }
}
