//! Work modes and approval levels: what an agent may do, and which of its
//! tool calls ask first.
//!
//! Each agent has its own [`PermissionMode`] and [`ApprovalLevel`], kept
//! in the [`AgentHub`](super::AgentHub) so spawned agents start with their
//! parent's. Together they become the kernel policy's session-mode
//! ceiling, its approval level, and a per-tool `on`/`ask` table, applied
//! to the agent's kernel before every piece of work and straight away
//! when the user switches, so the switch takes effect at the agent's next
//! tool call even mid-turn. A switch goes through
//! `Kernel::switch_permissions`, which records one `mode_change` entry
//! naming both tables (`agent/ask` → `agent/yolo`) before the policy
//! changes. `plan` is the terminal's plan mode (`/plan`; see
//! [`super::plan_mode`]).
//!
//! The levels:
//!
//! - `ask`: reads run; everything else asks, unless the project's "always
//!   allow" rules cover it (see [`super::approvals`]).
//! - `strict`: like `ask`, but the rules are ignored and stopping a
//!   background job asks too.
//! - `yolo`: nothing asks, and the agent's commands may only write inside
//!   its folder (see [`aura_exec_tools::confine`]). Where commands can't
//!   be confined they still ask, unless they plainly stay in the folder.
//!   A channel agent on this machine (member, coordinator or one of their
//!   subagents) is the exception: it acts for the user, so at `yolo` its
//!   commands are unconfined and its file tools reach any path the user
//!   can, the user's own checkout included (`harness::kernel`).
//! - `xyolo`: nothing asks and commands are not confined: they may change
//!   anything the user running the agent can. Only ever picked on
//!   purpose (the dropdown, `/approval xyolo`), never by Shift+Tab.
//!
//! A cloud agent's kernel runs on its machine, whose node runs every tool
//! without asking and its commands unconfined, as at `xyolo`. Its level
//! is still noted here, and applies once it is back on this machine.

use super::agent_events::AgentUi;
use super::handlers::system_message;
use super::subagents::AgentHub;
use super::LoopState;
use aura_agent_kernel::{tool_mode_class, Kernel, ToolModeClass};
use aura_core_types::{AgentId, ToolState, UserToolDefaults};
use aura_exec_tools::jobs::JOB_KILL_TOOL_NAME;
use aura_ui::{ApprovalLevel, PermissionMode, UiCommand};
use std::collections::BTreeMap;
use tracing::{info, warn};

/// What decides an agent's tool calls: its work mode and approval level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Permissions {
    pub mode: PermissionMode,
    pub approval: ApprovalLevel,
}

impl Permissions {
    pub(crate) const fn new(mode: PermissionMode, approval: ApprovalLevel) -> Self {
        Self { mode, approval }
    }

    /// Name of the permission table in the record: `agent/ask`.
    pub(crate) fn name(self) -> String {
        format!("{}/{}", self.mode.name(), self.approval.name())
    }
}

/// What an agent's chat says when the user switches it to plan mode.
pub(super) const PLAN_NOTE: &str =
    "Plan mode: the agent researches and writes a plan instead of changing \
    code. /plan again returns to the previous mode. Say \"implement\" or run /build to implement \
    the plan.";

/// Whether commands can be confined to the agent's folder here, which
/// `yolo` relies on to let them run without asking.
pub(crate) fn commands_confinable() -> bool {
    aura_exec_tools::confine::supported()
}

/// Whether `tool` runs without asking under `permissions`. The mode's
/// session ceiling is checked first, so this never widens what the mode
/// allows.
fn tool_state(
    permissions: Permissions,
    tool: &str,
    extra: &BTreeMap<String, ToolModeClass>,
) -> ToolState {
    if tool == JOB_KILL_TOOL_NAME {
        // Stopping a background job only touches a job the agent started.
        return if permissions.approval == ApprovalLevel::Strict {
            ToolState::Ask
        } else {
            ToolState::Allow
        };
    }
    if permissions.approval == ApprovalLevel::Xyolo {
        return ToolState::Allow;
    }
    if tool == aura_exec_tools::notes::EDIT_NOTE_TOOL_NAME
        && permissions.approval != ApprovalLevel::Strict
    {
        // The note's "Let the sidekick edit this note" is the user's
        // consent, given per note: the tool isn't offered without it.
        return ToolState::Allow;
    }
    let class = tool_mode_class(tool).or_else(|| extra.get(tool).copied());
    if permissions.approval == ApprovalLevel::Yolo {
        let unconfined_command = class == Some(ToolModeClass::Subprocess) && !commands_confinable();
        return if unconfined_command {
            ToolState::Ask
        } else {
            ToolState::Allow
        };
    }
    if tool == super::mode_tools::EXIT_PLAN_MODE_TOOL_NAME {
        // Where calls ask, so does leaving plan mode for the mode that
        // edits: the user's answer is their go for the plan.
        return ToolState::Ask;
    }
    match class {
        Some(ToolModeClass::Read | ToolModeClass::Invoke) => ToolState::Allow,
        _ => ToolState::Ask,
    }
}

/// The user tool defaults of `permissions` for an agent that has `tools`.
/// Tools not listed, such as ones installed at runtime, ask, except under
/// `yolo` with confinable commands, where everything runs.
pub(crate) fn user_defaults(permissions: Permissions, tools: &[String]) -> UserToolDefaults {
    // Integration tools, added at runtime, are classed by their effect.
    user_defaults_with(permissions, tools, &crate::integrations::tool_classes())
}

/// [`user_defaults`] with the integration tools' classes `extra`.
fn user_defaults_with(
    permissions: Permissions,
    tools: &[String],
    extra: &BTreeMap<String, ToolModeClass>,
) -> UserToolDefaults {
    let unconfined = permissions.approval == ApprovalLevel::Xyolo;
    if unconfined || (permissions.approval == ApprovalLevel::Yolo && commands_confinable()) {
        return UserToolDefaults::full_access();
    }
    // The note tools join a sidekick chat's turn after its tool list.
    let notes = aura_exec_tools::notes::NOTE_TOOL_NAMES.map(str::to_owned);
    let per_tool: BTreeMap<String, ToolState> = tools
        .iter()
        .chain(extra.keys())
        .chain(notes.iter())
        .filter_map(|tool| {
            let state = tool_state(permissions, tool, extra);
            (state == ToolState::Allow).then(|| (tool.clone(), state))
        })
        .collect();
    UserToolDefaults::default_permissions(per_tool, ToolState::Ask)
}

/// Make `kernel` evaluate its next tool calls under `permissions`.
pub(crate) fn apply(kernel: &Kernel, permissions: Permissions, tools: &[String]) {
    let defaults = user_defaults(permissions, tools);
    kernel.policy().reconfigure(|config| {
        config.mode = permissions.mode.agent_mode();
        config.approval = permissions.approval;
        config.user_default = defaults;
    });
}

/// Show `agent_id` its mode and approval level.
pub(super) async fn send_mode(state: &LoopState<'_>, agent_id: AgentId) {
    let permissions = state.hub.permissions_of(agent_id);
    let ui = AgentUi::new(state.commands.clone(), agent_id);
    ui.send(UiCommand::SetMode(permissions.mode)).await;
    ui.send(UiCommand::SetApproval(permissions.approval)).await;
}

/// Switch `agent_id` to `mode` (`/mode`, `/plan`), whether it is idle or
/// at work.
pub(super) async fn set_mode(state: &mut LoopState<'_>, agent_id: AgentId, mode: PermissionMode) {
    let approval = state.hub.permissions_of(agent_id).approval;
    set_permissions(state, agent_id, Permissions::new(mode, approval)).await;
}

/// Switch `agent_id` to approval `level` (`/approval`, Shift+Tab), whether
/// it is idle or at work.
pub(super) async fn set_approval(
    state: &mut LoopState<'_>,
    agent_id: AgentId,
    level: ApprovalLevel,
) {
    let mode = state.hub.permissions_of(agent_id).mode;
    set_permissions(state, agent_id, Permissions::new(mode, level)).await;
}

async fn set_permissions(state: &LoopState<'_>, agent_id: AgentId, permissions: Permissions) {
    let same_mode = state.hub.permissions_of(agent_id).mode == permissions.mode;
    if same_mode && state.cloud.node_writes(agent_id) {
        switch_on_machine(state, agent_id, permissions.approval).await;
        return;
    }
    let Some(kernel) = state.kernel_for(agent_id) else {
        AgentUi::new(state.commands.clone(), agent_id)
            .send(UiCommand::ShowError(
                "No open session to change the mode of".to_string(),
            ))
            .await;
        return;
    };
    switch(state, agent_id, &kernel, permissions, PLAN_NOTE).await;
}

/// Switch cloud agent `agent_id`, whose kernel runs on its machine, to
/// approval `level`. Nothing here can write its record or change its
/// node's policy, so the switch is noted in the hub, as leaving plan mode
/// is ([`leave_plan_mode_of`]), and its kernel follows it once it is back
/// here. Its machine never asks and never confines commands, so it runs
/// as at `xyolo` until then; any other level says so.
async fn switch_on_machine(state: &LoopState<'_>, agent_id: AgentId, level: ApprovalLevel) {
    let ui = AgentUi::new(state.commands.clone(), agent_id);
    let from = state.hub.permissions_of(agent_id);
    let to = Permissions::new(from.mode, level);
    if from == to {
        send_mode(state, agent_id).await;
        return;
    }
    state.hub.set_permissions(agent_id, to);
    info!(%agent_id, from = %from.name(), to = %to.name(), "Changed the approval of a cloud agent");
    announce_switch(state, &ui, agent_id, (from, to), PLAN_NOTE).await;
    if let Some(note) = machine_note(level) {
        ui.send(UiCommand::ShowWarning(note)).await;
    }
}

/// What a cloud agent switched to `level` is told about its machine:
/// nothing at `xyolo`, which is how its machine runs.
fn machine_note(level: ApprovalLevel) -> Option<String> {
    (level != ApprovalLevel::Xyolo).then(|| {
        format!(
            "This agent's cloud machine runs every tool without asking and doesn't confine \
             its commands (as at xyolo); {level} applies once it is back on this machine"
        )
    })
}

/// Switch `agent_id`, whose kernel is `kernel`, to work `mode`, keeping its
/// approval level. Reports failures itself and returns `false`.
pub(super) async fn switch_mode(
    state: &LoopState<'_>,
    agent_id: AgentId,
    kernel: &Kernel,
    mode: PermissionMode,
) -> bool {
    let approval = state.hub.permissions_of(agent_id).approval;
    let to = Permissions::new(mode, approval);
    switch(state, agent_id, kernel, to, PLAN_NOTE).await
}

/// Take `agent`, whose kernel isn't here (a cloud agent's runs on its
/// machine), out of plan mode into the mode it had before, as its next
/// turn's request to its machine then says. Its chat and every row it is
/// on show the new mode at once. Returns whether it was in plan mode.
pub(crate) async fn leave_plan_mode_of(hub: &AgentHub, agent: AgentId) -> bool {
    if hub.mode_of(agent) != PermissionMode::Plan {
        return false;
    }
    let back = hub.exit_plan_mode(agent);
    let approval = hub.permissions_of(agent).approval;
    hub.set_permissions(agent, Permissions::new(back, approval));
    info!(%agent, mode = %back, "Left plan mode");
    AgentUi::new(hub.commands().clone(), agent)
        .send(UiCommand::SetMode(back))
        .await;
    hub.send_agent_list().await;
    true
}

/// Whether a call of `tool` is implementation, not planning: it edits a
/// file, commits or pushes. A cloud machine doesn't hold an agent to plan
/// mode's ceiling, so its planning turns can do this.
pub(crate) fn implements(tool: &str) -> bool {
    matches!(
        tool_mode_class(tool),
        Some(ToolModeClass::FileWrite | ToolModeClass::WorkspaceMutation)
    ) || matches!(tool, "git_push" | "git_commit_push" | "git_ship")
}

/// [`switch_mode`] to plan mode for the reason `note` gives, which the
/// agent's chat shows instead of what it says when the user switches.
pub(super) async fn enter_plan_mode(
    state: &LoopState<'_>,
    agent_id: AgentId,
    kernel: &Kernel,
    note: &str,
) -> bool {
    let approval = state.hub.permissions_of(agent_id).approval;
    let to = Permissions::new(PermissionMode::Plan, approval);
    switch(state, agent_id, kernel, to, note).await
}

/// Switch `agent_id`, whose kernel is `kernel`, to `to`: record the
/// switch, then change the policy its kernel evaluates the next tool call
/// with; a switch into plan mode says `plan_note`. Reports failures itself
/// and returns `false`.
async fn switch(
    state: &LoopState<'_>,
    agent_id: AgentId,
    kernel: &Kernel,
    to: Permissions,
    plan_note: &str,
) -> bool {
    let ui = AgentUi::new(state.commands.clone(), agent_id);
    let from = state.hub.permissions_of(agent_id);
    if from == to {
        send_mode(state, agent_id).await;
        return true;
    }
    let defaults = user_defaults(to, &state.hub.tool_names());
    if let Err(e) = kernel
        .switch_permissions(
            to.mode.agent_mode(),
            to.approval,
            defaults,
            &from.name(),
            &to.name(),
        )
        .await
    {
        warn!(%agent_id, error = %e, "Failed to record the mode change via kernel");
        ui.send(UiCommand::ShowError(format!(
            "Could not record the mode change, so it was not made: {e}"
        )))
        .await;
        return false;
    }
    state.hub.set_permissions(agent_id, to);
    info!(%agent_id, from = %from.name(), to = %to.name(), "Changed permissions");
    announce_switch(state, &ui, agent_id, (from, to), plan_note).await;
    super::policies::send_policies_of(state, agent_id).await;
    if from.mode != to.mode {
        // Every row the agent is on marks plan mode, not only its chat.
        state.hub.send_agent_list().await;
    }
    true
}

/// Show what changed between `from` and `to` (mode and/or approval), with
/// `plan_note` for a switch into plan mode.
async fn announce_switch(
    state: &LoopState<'_>,
    ui: &AgentUi,
    agent_id: AgentId,
    (from, to): (Permissions, Permissions),
    plan_note: &str,
) {
    if from.mode != to.mode {
        ui.send(UiCommand::SetMode(to.mode)).await;
        ui.send(UiCommand::ShowSuccess(format!(
            "Mode: {} — {}",
            to.mode,
            to.mode.description()
        )))
        .await;
        // The software factory's planning says nothing here: its plan
        // shows as a card once written.
        if to.mode == PermissionMode::Plan && !plan_note.is_empty() {
            ui.send(system_message(plan_note.to_string())).await;
        }
    }
    if from.approval != to.approval {
        ui.send(UiCommand::SetApproval(to.approval)).await;
        ui.send(UiCommand::ShowSuccess(format!(
            "Approval: {} — {}",
            to.approval,
            to.approval.description()
        )))
        .await;
        if to.approval == ApprovalLevel::Yolo {
            warn_if_unconfined(state, agent_id).await;
        }
        if to.approval == ApprovalLevel::Xyolo && !state.cloud.node_writes(agent_id) {
            ui.send(UiCommand::ShowWarning(XYOLO_WARNING.to_string()))
                .await;
        }
    }
}

/// What switching an agent on this machine to `xyolo` warns about.
const XYOLO_WARNING: &str = "xYOLO: nothing asks and commands are not confined to this folder; \
     they can change anything your user can on this machine";

/// Tell `agent_id` when it is at `yolo` but its commands can't be confined.
pub(super) async fn warn_if_unconfined(state: &LoopState<'_>, agent_id: AgentId) {
    if state.hub.permissions_of(agent_id).approval != ApprovalLevel::Yolo || commands_confinable() {
        return;
    }
    AgentUi::new(state.commands.clone(), agent_id)
        .send(UiCommand::ShowWarning(
            "Commands can't be confined to this folder here (Linux Landlock is \
             unavailable), so commands that may reach outside it still ask"
                .to_string(),
        ))
        .await;
}

pub(crate) mod self_switch;
#[cfg(test)]
mod tests;
