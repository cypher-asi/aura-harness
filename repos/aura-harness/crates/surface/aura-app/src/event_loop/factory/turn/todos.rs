//! Recover a missed stream from the conversation before closing the task.
use super::*;
use crate::event_loop::agents::{replay_todo_call, result_text};
use aura_exec_tools::todo::{apply_reports, TodoItem};

/// Start with known steps for merge-only turns. No relevant event means
/// leave the stream alone. Reports and tool results must stay interleaved:
/// a later assignment can legitimately reopen a step.
pub(crate) fn todo_list(
    messages: &[Message],
    prompt: Option<&str>,
    mut list: Vec<TodoItem>,
) -> Option<Vec<TodoItem>> {
    let mut calls = HashMap::new();
    let mut updated = false;
    for message in messages.iter().skip(turn_start(messages, prompt)) {
        for block in &message.content {
            let next = match block {
                ContentBlock::ToolUse { id, name, input } => {
                    calls.insert(id, (name.as_str(), input));
                    continue;
                }
                ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    is_error,
                } => {
                    let Some((name, input)) = calls.remove(tool_use_id) else {
                        continue;
                    };
                    replay_todo_call(&list, name, input, &result_text(content), *is_error)
                }
                ContentBlock::Text { text } if message.role == Role::User => {
                    apply_reports(&list, text)
                }
                _ => None,
            };
            if let Some(next) = next {
                list = next;
                updated = true;
            }
        }
    }
    updated.then_some(list)
}
