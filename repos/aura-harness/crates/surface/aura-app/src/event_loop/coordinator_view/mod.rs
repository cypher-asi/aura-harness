//! What a channel's coordinator can see and steer without doing any of
//! the work: its channel's merge queue ([`QueueStatusTool`], and the
//! changes of [`actions`]), its channel's tasks and plans
//! ([`ChannelTasksTool`]), its members' cloud machines ([`machines`]:
//! their status, and replacing a stuck one), what its members did
//! ([`member_log`]), its members themselves ([`members`]: archive, stop,
//! retry, plan fallbacks), a notice as entries land, fail or park
//! ([`notify`]), word of members held on trouble ([`troubles`]) and on a
//! plan limit only the user lifts ([`plan_holds`]), and the fix for
//! members held on a refused sign-in ([`sign_in`]).
//!
//! ## Invariants
//!
//! - Only a channel's coordinator gets the tools (its turns offer them,
//!   `subagents::setup`), and only for its own channel: the caller is
//!   looked up by its id, never by an argument.
//! - The views read what the hub already holds (the queue, mirrored from the
//!   cloud runner when it runs one, and the drawer's task files) and
//!   change nothing.
//! - Nothing secret is in what they return: branch names, shas, PR
//!   addresses, task titles, cut test output, and redacted logs.
//! - A coordinator is woken only for what it can act on: trouble it can't
//!   fix goes to its channel, which wakes no model ([`troubles`]). A plan
//!   limit only the user lifts is the exception: the channel and the
//!   coordinator hear of it at once, once per account and limit window
//!   ([`plan_holds`]), so the coordinator stops sending work into it.

pub(crate) mod actions;
pub(crate) mod lease;
pub(crate) mod machines;
pub(crate) mod member_log;
pub(crate) mod members;
pub(crate) mod notify;
pub(crate) mod plan_holds;
pub(crate) mod queue;
pub(crate) mod runner;
pub(crate) mod sign_in;
pub(crate) mod tasks;
pub(crate) mod troubles;
pub(crate) mod work;

#[cfg(test)]
mod tests;

/// What the hub keeps for the coordinators' care of their members: their
/// asks of the members' cloud machines ([`machines`]) and of the members
/// ([`members`]), the held members told of ([`troubles`]), the sign-in
/// fixes ([`sign_in`]), the local git workers keeping the user's checkout
/// in step ([`super::local_git`]), and the coordinators asked to start
/// todos nobody is on ([`super::keep_going`]).
#[derive(Default)]
pub(crate) struct Coordinated {
    pub(crate) machines: machines::MachineDesk,
    pub(crate) members: members::MemberDesk,
    pub(crate) troubles: troubles::Troubles,
    /// Members stopped on a limit only the user lifts, per account window
    pub(crate) plan_holds: plan_holds::PlanHolds,
    pub(crate) sign_in: sign_in::SignInDesk,
    pub(crate) local_git: super::local_git::LocalGitDesk,
    pub(crate) keep_going: super::keep_going::KeepGoing,
    /// The channels' target branches, for the channel form
    pub(crate) channel_targets: super::channel_target::ChannelTargets,
    /// Members' checkpoints of their unshipped work
    pub(crate) checkpoints: super::checkpoints::Checkpoints,
}

use super::subagents::{lock, AgentHub};
use super::HubLink;
use crate::agent_definitions::{CHANNEL_TASKS_TOOL_NAME, QUEUE_STATUS_TOOL_NAME};
use async_trait::async_trait;
use aura_core_types::{AgentId, ToolDefinition, ToolResult};
use aura_exec_tools::{Tool, ToolContext, ToolError};
use serde::Deserialize;
use std::sync::Arc;

/// The tools' definitions, which a coordinator's turns offer.
#[must_use]
pub fn coordinator_view_tool_definitions() -> Vec<ToolDefinition> {
    vec![
        ToolDefinition::new(
            QUEUE_STATUS_TOOL_NAME,
            "Read your channel's merge queue as its QUEUE tab shows it: each entry's id, PR, \
             branch, owner, state (queued, testing, landed, failed, parked), times, where it was tested, \
             merge commit and why it failed; what is under test and for how many minutes, and under \
             testing.live how each such run does: its step, percent done and minutes left, test count, \
             last feed lines, when it last said anything, quiet_minutes and stuck (silent 10 minutes or \
             more); whether main is broken; why the queue holds itself (hold: kind runner, forge_unavailable, lease_lost or systemic, reason, retry_at, excerpt; \
             systemic: several branches failed one way, so give the cause one owner, stop requeueing, don't ask members to fix their PRs); recent landings; \
             and recent_runs, the queue's own record of each run (single, batch, each bisection round, runs cut off by a restart) \
             with its entries, base/merge/landed commits, seconds per step, outcome (landed, partly, \
             failed, split, requeued, held, interrupted) and cause (clean, flaky, entry, conflict, \
             batch, target_broken, forge, lease, timeout, stall, restart, runner, cancelled, other) and output (what its failed step printed last), \
             with run_stats counting outcomes and causes and summing minutes per cause over the \
             last 50 runs. Read-only.",
            serde_json::json!({
                "type": "object",
                "properties": {
                    "since": {"type": "string", "description": "RFC 3339 time: only entries that changed at or after it."},
                    "state": {"type": "string", "enum": ["queued", "testing", "landed", "failed", "parked"]},
                    "limit": {"type": "integer", "minimum": 1, "maximum": queue::MAX_LIMIT, "description": "Most entries listed (default 30)."},
                    "runs": {"type": "integer", "minimum": 0, "maximum": queue::runs::MAX_RUNS, "description": "Most runs listed under recent_runs, newest first (default 10); run_stats always covers the last 50."}
                }
            }),
        ),
        channel_tasks_definition(),
    ]
    .into_iter()
    .chain(actions::ActionKind::ALL.iter().map(|kind| kind.definition()))
    .chain(machines::definitions().into_iter().chain(work::definitions()))
    .chain([
        lease::lease_definition(),
        lease::release_definition(),
        member_log::definition(),
        members::definition(),
        runner::definition(),
        sign_in::definition(),
        super::local_git::tool::definition(),
    ])
    .collect()
}

/// The `channel_tasks` tool's definition.
fn channel_tasks_definition() -> ToolDefinition {
    ToolDefinition::new(
        CHANNEL_TASKS_TOOL_NAME,
        "Read your channel's tasks as its to-do drawer shows them (each with its agent, \
         state, plan and progress) and where each member is in the factory (planning, \
         building, shipping) with the plan it builds. Read-only.",
        serde_json::json!({
            "type": "object",
            "properties": {
                "limit": {"type": "integer", "minimum": 1, "maximum": tasks::MAX_LIMIT, "description": "Most tasks listed (default 40)."}
            }
        }),
    )
}

/// The channel `caller` coordinates, unless it coordinates none.
pub(crate) async fn coordinated_channel(hub: &AgentHub, caller: AgentId) -> Option<String> {
    let caller = caller.to_hex();
    super::channels::channel_summaries(hub)
        .await
        .ok()?
        .into_iter()
        .find(|channel| channel.coordinator_id == caller)
        .map(|channel| channel.id)
}

/// The channel `caller` coordinates or is a lead in, for the views of it
/// a lead shares with its coordinator; `None` when it does neither.
pub(crate) async fn viewed_channel(hub: &AgentHub, caller: AgentId) -> Option<String> {
    if let Some(channel) = coordinated_channel(hub, caller).await {
        return Some(channel);
    }
    if !super::channels::runs_members_agent(hub, caller) {
        return None;
    }
    super::inbox::member_channel(hub, caller).map(|(channel, _, _)| channel)
}

/// The hub and the channel the turn's caller coordinates or leads in, or
/// what it is told when it does neither.
async fn scope(
    link: &HubLink,
    ctx: &ToolContext,
    tool: &str,
) -> Result<(Arc<AgentHub>, String), String> {
    let refused =
        || format!("{tool}: only a channel's coordinator reads its channel's queue and tasks");
    let (Some(caller), Some(hub)) = (ctx.caller_agent_id, link.hub()) else {
        return Err(refused());
    };
    let channel = viewed_channel(&hub, caller).await.ok_or_else(refused)?;
    Ok((hub, channel))
}

#[derive(Debug, Default, Deserialize)]
struct QueueArgs {
    #[serde(default)]
    since: Option<String>,
    #[serde(default)]
    state: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
    #[serde(default)]
    runs: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
struct TasksArgs {
    #[serde(default)]
    limit: Option<usize>,
}

/// `queue_status`.
pub struct QueueStatusTool {
    link: HubLink,
}

impl QueueStatusTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for QueueStatusTool {
    fn name(&self) -> &str {
        QUEUE_STATUS_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        coordinator_view_tool_definitions().remove(0)
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let args: QueueArgs = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("queue_status: {e}")))?;
        let since = match args
            .since
            .as_deref()
            .map(chrono::DateTime::parse_from_rfc3339)
        {
            Some(Ok(at)) => Some(at.with_timezone(&chrono::Utc)),
            Some(Err(e)) => {
                return Err(ToolError::InvalidArguments(format!(
                    "queue_status: since: {e}"
                )))
            }
            None => None,
        };
        let (_, channel) = match scope(&self.link, ctx, QUEUE_STATUS_TOOL_NAME).await {
            Ok(found) => found,
            Err(why) => return Ok(ToolResult::failure(QUEUE_STATUS_TOOL_NAME, why)),
        };
        let query = queue::QueueQuery {
            since,
            state: args.state,
            limit: args.limit.unwrap_or(queue::DEFAULT_LIMIT),
        };
        let runs = args.runs.unwrap_or(queue::runs::DEFAULT_RUNS);
        let read = super::factory::service::channel_queue(
            &channel,
            queue::MAX_LIMIT,
            queue::runs::MAX_RUNS,
        )
        .await;
        let Some(read) = read else {
            return Ok(ToolResult::success(
                QUEUE_STATUS_TOOL_NAME,
                serde_json::json!({"queue": null, "why": "this channel's project has no merge queue yet"}).to_string(),
            ));
        };
        let now = chrono::Utc::now();
        let status = queue::channel_status(&read, &query, runs, now);
        Ok(ToolResult::success(
            QUEUE_STATUS_TOOL_NAME,
            status.to_string(),
        ))
    }
}

/// `channel_tasks`.
pub struct ChannelTasksTool {
    link: HubLink,
}

impl ChannelTasksTool {
    #[must_use]
    pub fn new(link: HubLink) -> Self {
        Self { link }
    }
}

#[async_trait]
impl Tool for ChannelTasksTool {
    fn name(&self) -> &str {
        CHANNEL_TASKS_TOOL_NAME
    }

    fn definition(&self) -> ToolDefinition {
        coordinator_view_tool_definitions().remove(1)
    }

    async fn execute(
        &self,
        ctx: &ToolContext,
        args: serde_json::Value,
    ) -> Result<ToolResult, ToolError> {
        let args: TasksArgs = serde_json::from_value(args)
            .map_err(|e| ToolError::InvalidArguments(format!("channel_tasks: {e}")))?;
        let (hub, channel) = match scope(&self.link, ctx, CHANNEL_TASKS_TOOL_NAME).await {
            Ok(found) => found,
            Err(why) => return Ok(ToolResult::failure(CHANNEL_TASKS_TOOL_NAME, why)),
        };
        let task_views = super::tasks::channel_task_views(&hub, &channel)
            .await
            .unwrap_or_default();
        let members = member_stages(&hub, &channel).await;
        let view = tasks::channel_tasks(
            &task_views,
            &members,
            args.limit.unwrap_or(tasks::DEFAULT_LIMIT),
        );
        Ok(ToolResult::success(
            CHANNEL_TASKS_TOOL_NAME,
            view.to_string(),
        ))
    }
}

/// Each member of channel `channel` with its factory stage and plan.
async fn member_stages(hub: &AgentHub, channel: &str) -> Vec<tasks::MemberStage> {
    let members = super::channels::member_ids(hub, channel)
        .await
        .unwrap_or_default();
    let mut works: std::collections::HashMap<AgentId, serde_json::Value> = members
        .iter()
        .filter_map(|&agent| Some((agent, super::checkpoints::work_json(hub, agent)?)))
        .collect();
    let registry = lock(&hub.registry);
    members
        .into_iter()
        .map(|agent| {
            let built = hub.factory_flows.progress.get(agent);
            let plan = hub
                .factory_flows
                .plan_of(agent)
                .or_else(|| built.as_ref().map(|built| built.path.clone()));
            let progress = built
                .filter(|built| plan.as_deref() == Some(built.path.as_str()))
                .map(|built| built.plan.progress());
            tasks::MemberStage {
                agent: agent.to_hex(),
                name: registry
                    .find(agent)
                    .map_or_else(|| agent.to_hex(), |found| found.name.clone()),
                stage: hub.factory_flows.stage_of(agent),
                plan,
                progress,
                work: works.remove(&agent),
            }
        })
        .collect()
}
