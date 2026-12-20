//! Session [`AgentMode`] gate — the first stage of tool authorization.
//!
//! Every `Delegate` proposal is classified into a [`GatedAction`] and
//! checked against the session mode with [`DefaultModeGate`] before
//! capabilities, scope, integrations, or the per-tool `on`/`off`/`ask`
//! state are consulted. The mode is a ceiling: it can only deny.
//!
//! Classification is an explicit table keyed by tool name. A tool that
//! is not in the table is treated as [`GatedAction::Network`] (an
//! unclassified external effect) so that runtime-installed, MCP, or
//! newly added tools are denied outside `Agent` mode until someone
//! classifies them.

use super::verdict::PolicyVerdict;
use super::Policy;
use aura_core_modes::{AgentMode, DefaultModeGate, GatedAction, ModeGate};
use aura_core_types::ToolCall;

/// Effect class of a known tool, before path-sensitive refinement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolModeClass {
    /// Reads workspace files or agent state.
    Read,
    /// Creates, edits, or deletes a workspace file named by `args.path`.
    FileWrite,
    /// Writes a markdown document outside the workspace (specs).
    MarkdownDocument,
    /// Mutates the workspace without naming a single file (e.g. a commit).
    WorkspaceMutation,
    /// Runs a subprocess.
    Subprocess,
    /// Calls or mutates an external system.
    Network,
    /// Starts, controls, or delegates to another agent or automaton.
    Spawn,
    /// Read-only or bookkeeping tool invocation.
    Invoke,
}

/// Explicit mode classification for a tool name. `None` means the tool
/// is unclassified and [`gated_action`] falls back to
/// [`GatedAction::Network`].
#[must_use]
pub fn tool_mode_class(tool: &str) -> Option<ToolModeClass> {
    use ToolModeClass as C;
    let class = match tool {
        "read_file" | "list_files" | "stat_file" | "find_files" | "search_code"
        | "get_agent_state" | "list_agents" | "todo_write" | "job_output" | "recall"
        | "channel_tasks" | "cloud_status" | "member_log" | "unsaved_work"
        | "published_ports" | "list_models" => C::Read,

        // The Notes sidekick reading the user's notes.
        "read_note" | "search_notes" => C::Read,

        "write_file" | "edit_file" | "delete_file" => C::FileWrite,

        "create_spec"
        | "update_spec"
        | "update_spec_section"
        | "append_to_spec"
        | "delete_spec"
        | "create_plan"
        // The Notes sidekick's edit of its own note, a Markdown file.
        | "edit_note" => C::MarkdownDocument,

        "git_commit" | "git_start_task" | "local_git" => C::WorkspaceMutation,

        "run_command" | "job_kill" => C::Subprocess,

        "git_push"
        | "git_commit_push"
        | "git_ship"
        | "git_checkpoint"
        | "checkpoint_now"
        | "recover_work"
        | "post_to_feed"
        | "record_usage"
        | "create_task"
        | "update_task"
        | "delete_task"
        | "transition_task"
        | "update_project"
        // Model selection persists configuration for the caller's chat.
        | "select_model"
        | "computer"
        // A preview link opens a port of the host to the user.
        | "publish_port"
        | "unpublish_port" => C::Network,

        "spawn_agent" | "task" | "assign" | "delegate_task" | "send_to_agent"
        | "cloud_replace" | "manage_members" | "refresh_sign_in" | "agent_lifecycle"
        | "run_task" | "start_dev_loop" | "pause_dev_loop" | "stop_dev_loop" => C::Spawn,

        "list_specs" | "get_spec" | "list_tasks" | "list_projects" | "get_project"
        | "check_budget" | "get_task_context" | "task_done" | "submit_plan" => C::Invoke,

        // The agent's own memories (kernel records) and channel posts:
        // they change no file, so planning keeps them.
        "remember"
        | "edit_memory"
        | "forget"
        | "post_to_channel"
        // Read-only lookups on the public web: Plan and Ask may research,
        // Debug stays offline.
        | "web_search"
        | "web_fetch" => C::Invoke,

        // The caller's own work mode. They must pass in plan mode, or
        // an agent there could never leave it: the event loop decides
        // what each may do (aura-app's `mode_tools`).
        "enter_plan_mode" | "exit_plan_mode" => C::Invoke,

        _ => return queue_tool_class(tool),
    };
    Some(class)
}

/// Mode classification of the merge queue's coordinator tools: the
/// lookups are reads; every command that changes the queue, its lease
/// or its runner controls other agents' work, like a spawn.
fn queue_tool_class(tool: &str) -> Option<ToolModeClass> {
    match tool {
        "queue_status" | "queue_lease" => Some(ToolModeClass::Read),
        "queue_requeue"
        | "queue_cancel"
        | "queue_prioritize"
        | "queue_unpark"
        | "queue_hold"
        | "queue_resume"
        | "queue_release_lease"
        | "queue_runner" => Some(ToolModeClass::Spawn),
        _ => None,
    }
}

/// Classify a tool call into the [`GatedAction`] the mode gate checks.
#[must_use]
pub fn gated_action(tool_call: &ToolCall) -> GatedAction {
    gated_action_as(tool_call, tool_mode_class(&tool_call.tool))
}

/// Classify `tool_call`, whose tool has mode class `class`.
fn gated_action_as(tool_call: &ToolCall, class: Option<ToolModeClass>) -> GatedAction {
    match class {
        Some(ToolModeClass::Read) => GatedAction::ReadFile,
        Some(ToolModeClass::FileWrite) => {
            if targets_markdown(&tool_call.args) {
                GatedAction::WriteMarkdown
            } else {
                GatedAction::WriteNonMarkdown
            }
        }
        Some(ToolModeClass::MarkdownDocument) => GatedAction::WriteMarkdown,
        Some(ToolModeClass::WorkspaceMutation) => GatedAction::WriteNonMarkdown,
        Some(ToolModeClass::Subprocess) => GatedAction::Subprocess,
        Some(ToolModeClass::Network) | None => GatedAction::Network,
        Some(ToolModeClass::Spawn) => GatedAction::SpawnAgent,
        Some(ToolModeClass::Invoke) => GatedAction::ToolInvoke {
            name: tool_call.tool.clone(),
        },
    }
}

fn targets_markdown(args: &serde_json::Value) -> bool {
    args.get("path")
        .and_then(serde_json::Value::as_str)
        .and_then(|path| std::path::Path::new(path).extension())
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md") || ext.eq_ignore_ascii_case("markdown"))
}

impl Policy {
    /// Run the session mode gate for `tool_call`. `None` means the
    /// mode permits the call and later stages decide.
    pub(super) fn check_mode(&self, tool_call: &ToolCall) -> Option<PolicyVerdict> {
        let mode = self.mode();
        if mode == AgentMode::Agent {
            return None;
        }
        DefaultModeGate
            .check(
                mode,
                gated_action_as(tool_call, self.config().tool_class(&tool_call.tool)),
            )
            .err()
            .map(|violation| PolicyVerdict::Deny {
                reason: format!(
                    "Tool '{}' denied by {mode:?} mode: {violation}",
                    tool_call.tool
                ),
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::PolicyConfig;
    use aura_core_modes::AgentMode::{Agent, Ask, Debug, Plan};

    #[test]
    fn model_listing_is_read_only_and_selection_requires_agent_mode() {
        for (tool, class) in [
            ("list_models", ToolModeClass::Read),
            ("select_model", ToolModeClass::Network),
        ] {
            assert_eq!(tool_mode_class(tool), Some(class));
            let call = ToolCall::new(tool, serde_json::json!({}));
            for mode in [Agent, Plan, Ask, Debug] {
                let policy = Policy::new(PolicyConfig::default().with_mode(mode));
                assert_eq!(
                    policy.check_mode(&call).is_none(),
                    tool == "list_models" || mode == Agent,
                    "{tool} in {mode:?}"
                );
            }
        }
    }

    #[test]
    fn an_agent_in_plan_mode_may_call_the_tools_that_change_its_mode() {
        for tool in ["enter_plan_mode", "exit_plan_mode"] {
            assert_eq!(tool_mode_class(tool), Some(ToolModeClass::Invoke));
            let call = ToolCall::new(tool, serde_json::json!({}));
            for mode in [Agent, Plan] {
                let policy = Policy::new(PolicyConfig::default().with_mode(mode));
                assert!(policy.check_mode(&call).is_none(), "{tool} in {mode:?}");
            }
        }
        // What plan mode holds back is still held back.
        let ship = ToolCall::new("git_ship", serde_json::json!({}));
        let policy = Policy::new(PolicyConfig::default().with_mode(Plan));
        assert!(policy.check_mode(&ship).is_some());
    }

    #[test]
    fn lease_lookup_is_read_only_and_lease_release_requires_agent_mode() {
        for (tool, class) in [
            ("queue_lease", ToolModeClass::Read),
            ("queue_release_lease", ToolModeClass::Spawn),
        ] {
            assert_eq!(tool_mode_class(tool), Some(class));
            let call = ToolCall::new(tool, serde_json::json!({"reason": "stuck"}));
            for mode in [Agent, Plan, Ask, Debug] {
                let policy = Policy::new(PolicyConfig::default().with_mode(mode));
                assert_eq!(
                    policy.check_mode(&call).is_none(),
                    tool == "queue_lease" || mode == Agent,
                    "{tool} in {mode:?}"
                );
            }
        }
    }
}
