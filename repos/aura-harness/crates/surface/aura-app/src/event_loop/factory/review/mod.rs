//! The event loop's side of plan-only work ([`super::flow::review`]): the
//! plan a member wrote for the user's review, kept and shown in its
//! channel, and the user's answer, proceed or cancel.
//!
//! - [`plan_ready`]: a turn wrote a plan for review. It is kept with the
//!   channel it waits in, and the channel's chat says so under the
//!   member's name. The member stays in plan mode, its report held back.
//! - [`proceed`]: the user approved it. As written, the build starts as
//!   the factory starts any build; edited, the member first rewrites its
//!   plan to the user's version, and the factory builds the rewrite.
//! - [`cancel`]: the user, or the coordinator taking the work back,
//!   declined it. The flow ends, the coordinator is told and its todo
//!   cancelled, and the member is archived: nothing is left behind.
//! - [`sync_ui`]: after each loop event, the channels whose reviews
//!   changed are sent their list.
//!
//! # Invariants
//!
//! * Only a plan waiting at `Reviewing`, in the channel of the
//!   coordinator answering, is proceeded or cancelled. A member revising
//!   its plan can't be: its turn would race the answer.

use super::flow::{ReviewMark, ReviewedPlan, Stage};
use super::{hooks, plan_row};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::handlers::system_message;
use crate::event_loop::subagents::lock;
use crate::event_loop::turns::{Prompt, Request, Work};
use crate::event_loop::{agents, channels, inbox, modes, submit, LoopState};
use aura_core_types::time::now_ms;
use aura_core_types::AgentId;
use aura_exec_tools::plan_tools::PlanFile;
use aura_ui::events::{ChannelCommand, PlanDecision, PlanReviewAnswer, PlanReviewView};
use aura_ui::UiCommand;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use tracing::{info, warn};

#[cfg(test)]
mod tests;

/// Why an answer finds no plan to act on.
pub(crate) const NOT_WAITING: &str = "no plan of that member waits for your review";
/// Why an answer can't act while the member revises its plan.
pub(crate) const REVISING: &str =
    "the member is revising its plan: answer once the new one is back";

/// What the channel says under the member's name as its plan comes for
/// review: `revised` once it has been before.
pub(crate) fn ready_post(name: &str, revised: bool) -> String {
    let what = if revised { "Revised plan" } else { "Plan" };
    format!("{what} ready for your review: {name}. Proceed, edit or cancel it above the input.")
}

/// What the channel says under the member's name once its plan is
/// cancelled.
pub(crate) const CANCELLED_POST: &str = "Plan cancelled; nothing was built.";

/// What the member's chat says once the user cancelled its plan.
pub(crate) const CANCELLED_NOTE: &str =
    "The user cancelled this plan: nothing was built, and this member is archived.";

/// What the member's chat says as the user's go starts the build.
pub(crate) const APPROVED_NOTE: &str = "The user approved this plan: building it now.";

/// What the member's chat says as the user's edits come back to it.
pub(crate) const EDITED_NOTE: &str =
    "The user approved this plan with edits: rewriting it to match, then building it.";

/// The prompt asking a member to rewrite its plan at `path` to the user's
/// `edited` version, which is built right after.
pub(crate) fn rewrite_prompt(path: &str, edited: &str) -> String {
    format!(
        "The user reviewed your plan and approved it with edits. Rewrite the plan at `{path}` \
         with `create_plan` (set `path` to it) so it matches the edited version below: its \
         name, overview, todos and body. Change nothing else, start nothing, and end your turn \
         once it is written: the build starts right after.\n\n<edited_plan>\n{}\n</edited_plan>",
        edited.trim()
    )
}

/// After a turn of `agent` wrote the plan at `path` for review, `written`
/// being what its `create_plan` call gave: keep the plan for the user,
/// with the channel it waits in, and say so in that channel.
pub(crate) async fn plan_ready(
    state: &LoopState<'_>,
    agent: AgentId,
    path: &str,
    written: Option<PlanFile>,
) {
    let hub = Arc::clone(&state.hub);
    let revised = (hub.factory_flows.review_of(agent)).is_some_and(|mark| mark.plan.is_some());
    let read = {
        let hub = Arc::clone(&hub);
        tokio::task::spawn_blocking(move || inbox::member_channel(&hub, agent)).await
    };
    let Ok(Some((channel_id, _, _))) = read else {
        warn!(%agent, "A plan for review found no channel; it waits unseen");
        return;
    };
    let name = written
        .as_ref()
        .map(|plan| plan.meta.name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| path.to_string());
    let plan = ReviewedPlan {
        path: path.to_string(),
        name: name.clone(),
        text: written.map(|plan| plan.render()).unwrap_or_default(),
        at_ms: now_ms(),
        channel_id,
    };
    info!(%agent, %path, revised, "Software factory: the plan waits for the user's review");
    hub.factory_flows.set_reviewed(agent, plan);
    channels::surface::review_post(&hub, agent, ready_post(&name, revised)).await;
}

/// The plan the turn of plan-only `agent` (`messages`, started with
/// `prompt`) wrote, as its `create_plan` call gave it, for the user's
/// review; `None` for other work.
pub(crate) fn for_review(
    hub: &crate::event_loop::subagents::AgentHub,
    agent: AgentId,
    messages: &[aura_model::Message],
    prompt: Option<&str>,
) -> Option<PlanFile> {
    hub.factory_flows.review_of(agent)?;
    super::turn::written_plan(messages, prompt).map(|(_, plan)| plan)
}

/// Take up the user's `answer` to a plan waiting for review, showing why
/// when nothing could be done.
pub(crate) async fn answer(state: &mut LoopState<'_>, answer: PlanReviewAnswer) {
    let ids = (
        AgentId::from_hex(&answer.coordinator),
        AgentId::from_hex(&answer.member),
    );
    let (Ok(coordinator), Ok(member)) = ids else {
        warn!("A plan review answer named no agent");
        return;
    };
    let done = match answer.decision {
        PlanDecision::Proceed { edited } => proceed(state, coordinator, member, edited).await,
        PlanDecision::Cancel => cancel(state, coordinator, member).await,
    };
    if let Err(why) = done {
        let _ = state
            .commands
            .send(UiCommand::ShowError(format!("Plan review: {why}")))
            .await;
    }
}

/// The review of `member`'s plan in the channel `coordinator` runs, when
/// that plan waits at `Reviewing`.
///
/// # Errors
/// [`NOT_WAITING`] or [`REVISING`].
fn waiting(
    state: &LoopState<'_>,
    coordinator: AgentId,
    member: AgentId,
) -> Result<ReviewMark, String> {
    let mark = (state.hub.factory_flows.review_of(member))
        .filter(|mark| mark.coordinator == coordinator && mark.plan.is_some())
        .ok_or_else(|| NOT_WAITING.to_string())?;
    let flows = &state.hub.factory_flows;
    let busy = state.hub.is_working(member) || state.cloud.is_running(member);
    if flows.stage(member) != Some(Stage::Reviewing) || busy {
        return Err(REVISING.to_string());
    }
    Ok(mark)
}

/// The user approved `member`'s plan in the channel `coordinator` runs,
/// as written or `edited`: start its build, or its rewrite to the edits.
/// Returns what was done.
///
/// # Errors
/// Why nothing was ([`waiting`]).
pub(crate) async fn proceed(
    state: &mut LoopState<'_>,
    coordinator: AgentId,
    member: AgentId,
    edited: Option<String>,
) -> Result<String, String> {
    let mark = waiting(state, coordinator, member)?;
    let edited = edited.filter(|text| !text.trim().is_empty());
    let flows = &state.hub.factory_flows;
    let path = (flows.approve(member, edited.is_some())).ok_or_else(|| NOT_WAITING.to_string())?;
    let cloud = lock(&state.hub.cloud_members).contains(&member);
    let ui = AgentUi::new(state.commands.clone(), member);
    let work = if let Some(text) = &edited {
        ui.send(system_message(EDITED_NOTE.to_string())).await;
        Work::Prompt {
            prompt: Prompt::inbox(rewrite_prompt(&path, text), Request::Resume),
            shown: false,
        }
    } else {
        ui.send(system_message(APPROVED_NOTE.to_string())).await;
        if cloud {
            let text = mark.plan.map(|plan| plan.text).unwrap_or_default();
            cloud_build(state, member, &path, &text).await
        } else {
            hooks::build_work(false, &path, &[])
        }
    };
    info!(%member, edited = edited.is_some(), "Software factory: the user approved a plan");
    plan_row::stage_moved(state, member, Some(Stage::Reviewing), cloud).await;
    submit(state, member, work).await;
    Ok("proceeding".to_string())
}

/// The build of cloud `member`'s plan at `path`, `text` being the plan:
/// out of plan mode, with the plan's progress followed from now on, as
/// the factory starts a cloud build ([`hooks::after_cloud_turn`]).
async fn cloud_build(state: &LoopState<'_>, member: AgentId, path: &str, text: &str) -> Work {
    modes::leave_plan_mode_of(&state.hub, member).await;
    let todos = match PlanFile::parse(text) {
        Ok(plan) => {
            let todos: Vec<(String, String)> = (plan.meta.todos.iter())
                .map(|todo| (todo.id.clone(), todo.content.clone()))
                .collect();
            state.hub.factory_flows.progress.start(member, path, plan);
            todos
        }
        Err(_) => Vec::new(),
    };
    hooks::build_work(true, path, &todos)
}

/// The user, or the coordinator `by` taking the work back, cancelled
/// `member`'s plan: its flow ends, `by` is told and its todo cancelled,
/// and the member is archived. Returns what was done.
///
/// # Errors
/// Why nothing was ([`waiting`]), or why the member couldn't be archived
/// (its flow has ended and `by` was told by then).
pub(crate) async fn cancel(
    state: &mut LoopState<'_>,
    by: AgentId,
    member: AgentId,
) -> Result<String, String> {
    waiting(state, by, member)?;
    hooks::give_up_flow(&state.hub, member).await;
    let told = inbox::tell_cancelled(&state.hub, member, by);
    state.queued.drop_all(member);
    channels::surface::review_post(&state.hub, member, CANCELLED_POST.to_string()).await;
    AgentUi::new(state.commands.clone(), member)
        .send(system_message(CANCELLED_NOTE.to_string()))
        .await;
    info!(%member, told, "Software factory: a plan under review was cancelled");
    let archived = agents::archive_member(state, by, member).await;
    agents::send_agent_list(state).await;
    archived.map(|_| "Cancelled: nothing was built, and the member is archived.".to_string())
}

/// Send the plans waiting for review of each channel whose list changed
/// since the last call, an empty list to a channel that has none now.
pub(crate) async fn sync_ui(state: &LoopState<'_>) {
    let flows = &state.hub.factory_flows;
    if !flows.take_review_change() {
        return;
    }
    let mut by_channel: HashMap<String, Vec<PlanReviewView>> = HashMap::new();
    {
        let registry = lock(&state.hub.registry);
        for (agent, mark, revising) in flows.reviews() {
            let Some(plan) = mark.plan else {
                continue;
            };
            let view = PlanReviewView {
                member: agent.to_hex(),
                code: channels::code_or_name(&registry, agent),
                subject: mark.subject,
                path: plan.path,
                name: plan.name,
                text: plan.text,
                revising,
                at_ms: plan.at_ms,
            };
            by_channel.entry(plan.channel_id).or_default().push(view);
        }
    }
    let now: HashSet<String> = by_channel.keys().cloned().collect();
    for gone in flows.swap_review_channels(now) {
        by_channel.entry(gone).or_default();
    }
    for (channel_id, reviews) in by_channel {
        let command = ChannelCommand::PlanReviews {
            channel_id,
            reviews,
        };
        let _ = state.commands.send(UiCommand::Channel(command)).await;
    }
}
