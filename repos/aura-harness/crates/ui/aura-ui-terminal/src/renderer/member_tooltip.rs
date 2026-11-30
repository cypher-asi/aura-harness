//! What a channel member's second row says while it starts.

use crate::events::{AgentSummary, StartStep};

/// What a member starting on its cloud machine is doing: the step its
/// start panel is at, its place in the plan and for how long, those first
/// so a narrow row keeps them; else that it starts.
pub(super) fn starting_status(member: &AgentSummary) -> String {
    member
        .start_step
        .as_ref()
        .map_or_else(|| super::channel_side::STARTING.to_string(), step_status)
}

/// `Reconnecting 3/9 · Uploading build 42% · 18s`: what a start, a
/// reconnect or a node update is at, its place in the plan first, then
/// the step and how far it has got, then for how long.
pub(super) fn step_status(step: &StartStep) -> String {
    let title = if step.title.is_empty() {
        "Starting"
    } else {
        step.title.as_str()
    };
    let since = aura_core_types::time::now_ms().saturating_sub(step.since_ms);
    let elapsed = super::chat_panel::format_elapsed(std::time::Duration::from_millis(since));
    let percent = step
        .percent
        .map_or_else(String::new, |percent| format!(" {percent}%"));
    format!(
        "{title} {}/{} · {}{percent} · {elapsed}",
        step.index, step.total, step.label
    )
}
