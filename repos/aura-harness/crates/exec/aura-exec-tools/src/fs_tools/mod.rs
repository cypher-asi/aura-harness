//! Filesystem tool implementations.

mod cargo_toml_guard;
mod cmd;
mod delete;
mod diff;
mod edit;
mod find;
mod ls;
mod module_link;
mod read;
mod search;
mod stat;
mod walk;
mod write;

pub use cmd::{
    cmd_run_with_threshold, cmd_spawn, command_was_interrupted, command_was_stopped,
    commands_past_deadline, has_running_command, interrupt_commands, kill_commands,
    output_to_tool_result, register_past_deadline, register_tool_command, run_user_command,
    stop_commands, CmdRunTool, LiveOutput, MachineLine, OverdueCommand, PastDeadline, ProcessTags,
    RegisteredCommand, ShellEnv, ThresholdResult, UserCommand, UserCommandRun, AGENT_ID_VAR,
    HARNESS_PID_VAR, TOOL_USE_ID_VAR,
};
pub use delete::FsDeleteTool;
pub use edit::FsEditTool;
pub use find::FsFindTool;
pub use ls::FsLsTool;
pub use read::FsReadTool;
pub use search::SearchCodeTool;
pub use stat::FsStatTool;
pub use write::FsWriteTool;

use crate::error::ToolError;
use aura_core_types::ToolResult;

/// Run a blocking tool closure on the tokio blocking threadpool.
pub async fn spawn_blocking_tool<F>(f: F) -> Result<ToolResult, ToolError>
where
    F: FnOnce() -> Result<ToolResult, ToolError> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| ToolError::CommandFailed(format!("blocking task panicked: {e}")))?
}
