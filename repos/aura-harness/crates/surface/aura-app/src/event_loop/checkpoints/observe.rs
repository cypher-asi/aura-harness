//! Seeing each commit an agent makes, wherever it runs (R1.3): the
//! successful results of `git_commit`, `git_commit_push` and `git_ship`,
//! as every tool call reaches the UI through
//! [`crate::event_loop::agent_events::AgentUi`], the way
//! [`crate::event_loop::factory::observe`] sees pushes. Each one asks the
//! service for a checkpoint of its agent.
//!
//! Like the push sink, it is process-wide: set once, when the service
//! starts.

use aura_core_types::AgentId;
use aura_ui::UiCommand;
use std::sync::{Mutex, OnceLock, PoisonError};
use tokio::sync::mpsc;

/// The tools whose success means a new commit.
pub(crate) const COMMIT_TOOLS: &[&str] = &["git_commit", "git_commit_push", "git_ship"];
/// Most commit calls followed at once; the oldest are forgotten.
const MAX_OPEN_CALLS: usize = 1_024;

static COMMITS: OnceLock<mpsc::UnboundedSender<AgentId>> = OnceLock::new();
/// Ids of commit tool calls that started and have no result yet.
static OPEN_CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Send every agent seen committing from now on to `sink`. Only the
/// first call takes.
pub(crate) fn install(sink: mpsc::UnboundedSender<AgentId>) -> bool {
    COMMITS.set(sink).is_ok()
}

/// Whether `command` completes a commit tool call that succeeded.
pub(crate) fn commit_in(command: &UiCommand) -> bool {
    let mut open = OPEN_CALLS.lock().unwrap_or_else(PoisonError::into_inner);
    match command {
        UiCommand::ShowTool(tool) if COMMIT_TOOLS.contains(&tool.name.as_str()) => {
            if open.len() >= MAX_OPEN_CALLS {
                open.remove(0);
            }
            open.push(tool.id.clone());
            false
        }
        UiCommand::CompleteTool { id, success, .. } => {
            match open.iter().position(|open| open == id) {
                Some(at) => {
                    open.remove(at);
                    *success
                }
                None => false,
            }
        }
        _ => false,
    }
}

/// Hand `agent` to the service when `command` completes a commit.
pub(crate) fn record(agent: AgentId, command: &UiCommand) {
    if commit_in(command) {
        if let Some(sink) = COMMITS.get() {
            let _ = sink.send(agent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aura_ui::events::ToolData;

    fn start(id: &str, name: &str) -> UiCommand {
        UiCommand::ShowTool(ToolData {
            id: id.to_string(),
            name: name.to_string(),
            args: String::new(),
        })
    }

    fn done(id: &str, success: bool) -> UiCommand {
        UiCommand::CompleteTool {
            id: id.to_string(),
            result: String::new(),
            success,
        }
    }

    #[test]
    fn only_a_successful_commit_tool_counts() {
        assert!(!commit_in(&start("ckpt-1", "git_commit")));
        assert!(commit_in(&done("ckpt-1", true)));
        assert!(!commit_in(&done("ckpt-1", true)), "once");
        assert!(!commit_in(&start("ckpt-2", "git_ship")));
        assert!(!commit_in(&done("ckpt-2", false)), "a failed ship");
        assert!(!commit_in(&start("ckpt-3", "read_file")));
        assert!(!commit_in(&done("ckpt-3", true)), "not a commit tool");
    }
}
