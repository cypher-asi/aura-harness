//! An agent switching its own work mode: what the event loop does for
//! `enter_plan_mode` and `exit_plan_mode`
//! ([`crate::event_loop::mode_tools`]).
//!
//! # Invariants
//!
//! - Only the calling agent's mode changes, and only between plan mode
//!   and the mode it had before it: `read-only` and `debug` are the
//!   user's to leave, so an agent there can't plan its way out of them.
//! - A switch of an agent on this computer is recorded by its kernel
//!   before it takes effect ([`super::switch_mode`]), and holds from the
//!   agent's next tool call. A cloud agent's is noted on the hub, as the
//!   user's is, and its next turn's prompt follows it.
//! - Leaving plan mode while the software factory plans the agent's task
//!   moves the task on to its build, so what the turn builds is still
//!   shipped and reported. A plan that waited for the user's review is
//!   then no longer reviewed, and its channel is told so.
//! - Entering plan mode as a channel member that takes tasks starts the
//!   task's planning: the plan the turn writes is built right after it.
//! - A coordinator never plans itself, and a sub-agent works in the mode
//!   of the agent that started it: both are refused.

use super::{enter_plan_mode, leave_plan_mode_of, switch_mode, Permissions};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::factory::{hooks, plan_row};
use crate::event_loop::mode_tools::ModeToolKind;
use crate::event_loop::subagents::{lock, AgentHub};
use crate::event_loop::{channels, LoopState};
use aura_core_types::AgentId;
use aura_ui::{PermissionMode, UiCommand};
use std::sync::Arc;
use tracing::info;

/// What a coordinator that calls either tool is told.
const COORDINATOR: &str =
    "a coordinator doesn't plan or build itself: hand the work to a member with `assign`";
/// What a sub-agent that calls either tool is told.
const SUB_AGENT: &str = "a sub-agent works in the mode of the agent that started it";
/// What an agent whose switch could not be recorded is told.
const NOT_RECORDED: &str = "the mode change could not be recorded, so it was not made";

/// What an agent that switched, or had nothing to switch, is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ModeReply {
    /// The mode it is in now
    pub mode: PermissionMode,
    /// What happened, and what it does next
    pub text: String,
}

/// What the channel says under a member's name once it left plan mode
/// with its plan-only work, about `subject`, not reviewed.
pub(crate) fn left_review_post(subject: &str) -> String {
    format!("Left plan mode to build \"{subject}\": its plan no longer waits for your review.")
}

/// Whether `agent` may switch its own mode: any top-level agent that
/// works, so not a coordinator and not a sub-agent.
pub(crate) fn switches_own_mode(hub: &AgentHub, agent: AgentId) -> bool {
    refusal(hub, agent).is_none()
}

/// Why `agent` may not switch its own mode, if it may not.
fn refusal(hub: &AgentHub, agent: AgentId) -> Option<&'static str> {
    let registry = lock(&hub.registry);
    let definition = registry
        .find(agent)
        .and_then(|found| found.definition.as_deref());
    if channels::runs_members(definition) {
        Some(COORDINATOR)
    } else if registry.is_top_level_agent(agent) {
        None
    } else {
        Some(SUB_AGENT)
    }
}

/// Switch `caller` as its call of `kind` asks.
///
/// # Errors
/// Why its mode stays as it was.
pub(crate) async fn handle(
    state: &mut LoopState<'_>,
    caller: AgentId,
    kind: ModeToolKind,
) -> Result<ModeReply, String> {
    if let Some(why) = refusal(&state.hub, caller) {
        return Err(why.to_string());
    }
    match kind {
        ModeToolKind::Enter => enter(state, caller).await,
        ModeToolKind::Exit => leave(state, caller).await,
    }
}

/// Whether `agent` is one of the channel members that run in the cloud.
fn is_cloud_member(hub: &AgentHub, agent: AgentId) -> bool {
    lock(&hub.cloud_members).contains(&agent)
}

/// Take `agent` out of plan mode, into the mode it had before, and move
/// a task of its that was planning on to its build.
async fn leave(state: &mut LoopState<'_>, agent: AgentId) -> Result<ModeReply, String> {
    let hub = Arc::clone(&state.hub);
    let mode = hub.mode_of(agent);
    if mode != PermissionMode::Plan {
        let text = format!("You are not in plan mode (your mode is {mode}), so nothing changed.");
        return Ok(ModeReply { mode, text });
    }
    switch_out(state, agent).await?;
    let flows = &hub.factory_flows;
    let before = flows.stage(agent);
    let review = flows.review_of(agent);
    let builds = flows.build_unplanned(agent);
    info!(%agent, ?before, builds, "An agent left plan mode on its own");
    let mode = hub.mode_of(agent);
    let mut text = format!(
        "You left plan mode and are in {mode} mode: from your next tool call on you may edit \
         files, run commands, commit and ship."
    );
    if builds {
        plan_row::stage_moved(state, agent, before, is_cloud_member(&hub, agent)).await;
        text.push_str(
            " Your task builds now: when the work is done, ship it with `git_ship` and end \
             your turn with your report.",
        );
    }
    if let Some(mark) = review.filter(|_| builds) {
        channels::surface::review_post(&hub, agent, left_review_post(&mark.subject)).await;
        text.push_str(" Its plan no longer waits for the user's review; the channel was told.");
    }
    Ok(ModeReply { mode, text })
}

/// Put `agent` in plan mode, and start the planning of its task when it
/// is a channel member that takes tasks.
async fn enter(state: &mut LoopState<'_>, agent: AgentId) -> Result<ModeReply, String> {
    let hub = Arc::clone(&state.hub);
    match hub.mode_of(agent) {
        PermissionMode::Agent => {}
        mode @ PermissionMode::Plan => {
            let text = "You are already in plan mode, so nothing changed.".to_string();
            return Ok(ModeReply { mode, text });
        }
        mode @ (PermissionMode::ReadOnly | PermissionMode::Debug) => {
            return Err(format!(
                "the user put this session in {mode} mode; only they change it"
            ));
        }
    }
    switch_in(state, agent).await?;
    if hooks::takes_tasks(&hub, agent) {
        let before = hub.factory_flows.stage(agent);
        hub.factory_flows.replan(agent);
        plan_row::stage_moved(state, agent, before, is_cloud_member(&hub, agent)).await;
    }
    info!(%agent, "An agent entered plan mode on its own");
    // The turn's system prompt was written before the switch.
    let rules = hub.plan_mode_prompt(agent);
    Ok(ModeReply {
        mode: PermissionMode::Plan,
        text: format!("You are in plan mode now.\n\n{rules}"),
    })
}

/// Switch `agent` out of plan mode: through its kernel when that is
/// here, else on the hub (a cloud agent's kernel runs on its machine),
/// which its next turn follows. Never refused for want of a session: an
/// agent must always be able to leave.
async fn switch_out(state: &LoopState<'_>, agent: AgentId) -> Result<(), String> {
    match state.kernel_for(agent) {
        Some(kernel) => {
            let back = state.hub.exit_plan_mode(agent);
            if switch_mode(state, agent, &kernel, back).await {
                Ok(())
            } else {
                Err(NOT_RECORDED.to_string())
            }
        }
        None => {
            leave_plan_mode_of(&state.hub, agent).await;
            Ok(())
        }
    }
}

/// Switch `agent` into plan mode, as [`switch_out`] switches it out. Its
/// chat shows the mode, not the note a user's `/plan` gets.
async fn switch_in(state: &LoopState<'_>, agent: AgentId) -> Result<(), String> {
    match state.kernel_for(agent) {
        Some(kernel) => {
            if enter_plan_mode(state, agent, &kernel, "").await {
                Ok(())
            } else {
                Err(NOT_RECORDED.to_string())
            }
        }
        None => {
            let hub = &state.hub;
            let approval = hub.permissions_of(agent).approval;
            hub.set_permissions(agent, Permissions::new(PermissionMode::Plan, approval));
            AgentUi::new(state.commands.clone(), agent)
                .send(UiCommand::SetMode(PermissionMode::Plan))
                .await;
            hub.send_agent_list().await;
            Ok(())
        }
    }
}
