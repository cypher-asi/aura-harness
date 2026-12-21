//! A cloud agent's turns on the hub's task board ([`crate::event_loop::tasks`]),
//! as a local agent's turns are, so the TASKS tab lists its work under
//! the plan it writes or builds.
//!
//! A cloud machine keeps no task board of its own, so the hub keeps one
//! for it in the agent's project folder here: the folder whose TASKS tab
//! also follows the plan the agent builds ([`plan_row`]). The turn starts
//! its request ([`begin`]); its stream keeps it ([`touch`] on its first
//! tool call, so a turn that only answers is no task) and fills its items
//! ([`set_items`], from each todo list the machine streams); and it ends
//! with the turn ([`end`]), linked to the plan the turn wrote, read from
//! the conversation the hub copied back.
//!
//! The request that builds the factory's plan, and each follow-up while
//! it builds, is that plan's own ([`aura_ui::events::TaskView::builds`]),
//! as a local agent's `/build` is.
//!
//! [`plan_row`]: crate::event_loop::factory::plan_row

use super::*;
use crate::event_loop::factory::{turn, Stage};
use crate::event_loop::hud::todo_views;
use crate::event_loop::tasks::{request_state, summary_of};
use crate::event_loop::turns::{Prompt, Request};
use aura_exec_tools::todo::TodoItem;

/// Put `agent`'s cloud turn answering `prompt` on the task board, kept in
/// its project folder: a new request, or, for a harness notice (the ship
/// prompt among them), its latest task there again. An agent with no
/// project folder here gets none.
pub(in crate::event_loop) async fn begin(hub: &AgentHub, agent: AgentId, prompt: &Prompt) {
    let (folder, name) = {
        let registry = lock(&hub.registry);
        let name = registry.find(agent).map(|found| found.name.clone());
        (registry.project_folder(agent), name)
    };
    let Some(folder) = folder else {
        return;
    };
    let tasks = &hub.factory.tasks;
    match prompt.request {
        Request::Resume => tasks.resume_request(agent, &folder).await,
        Request::New | Request::Build => {
            let (plan, builds) = request_plan(hub, agent, prompt.request);
            tasks.begin_request(
                agent,
                folder,
                &name.unwrap_or_default(),
                &prompt.text,
                plan,
                builds,
            );
        }
    }
}

/// The plan a new request of `agent` works on, and whether the request
/// is that plan's own: the plan the factory builds, for its build prompt
/// and for every request while it builds; none otherwise. A planning
/// turn's plan is linked once the turn wrote it ([`end`]).
fn request_plan(hub: &AgentHub, agent: AgentId, request: Request) -> (Option<String>, bool) {
    let flows = &hub.factory_flows;
    let building = request == Request::Build || flows.stage(agent) == Some(Stage::Building);
    match flows.plan_of(agent).filter(|_| building) {
        Some(plan) => (Some(plan), true),
        None => (None, false),
    }
}

/// `agent`'s cloud turn did something: keep and show its task.
pub(super) async fn touch(hub: &AgentHub, agent: AgentId) {
    hub.factory.tasks.touch(agent).await;
}

/// `agent`'s machine streamed its todo list, `items`: its task's items
/// follow it, each with its todo id.
pub(super) async fn set_items(hub: &AgentHub, agent: AgentId, items: &[TodoItem]) {
    let views = todo_views(items);
    let items = items
        .iter()
        .map(|item| item.id.clone())
        .zip(views)
        .collect();
    hub.factory.tasks.set_items(agent, items).await;
}

/// Close the task with the same list the plan and drawer see, even if
/// the node's final progress event was missed while reconnecting.
async fn recover_items(
    hub: &AgentHub,
    agent: AgentId,
    messages: &[aura_model::Message],
    prompt: Option<&str>,
) {
    use crate::event_loop::factory::plan_row;
    let flows = &hub.factory_flows;
    if !plan_row::follows_sub_work(flows, agent) {
        return;
    }
    let seed = flows
        .progress
        .get(agent)
        .map(|built| aura_exec_tools::plan_tools::todo_items(&built.plan))
        .unwrap_or_default();
    let Some(items) = turn::todo_list(messages, prompt, seed) else {
        return;
    };
    let ui = AgentUi::new(hub.commands().clone(), agent);
    ui.send(UiCommand::SetTodos(todo_views(&items))).await;
    set_items(hub, agent, &items).await;
    plan_row::todos_updated(hub, &ui, agent, &items).await;
}

/// `agent`'s cloud turn ended as `outcome` says (`None`: no outcome came
/// back, which ends it failed): its task links to the plan the turn
/// wrote, if any, and closes as a local turn's request does.
pub(super) async fn end(hub: &AgentHub, agent: AgentId, outcome: Option<&TurnOutcome>) {
    let tasks = &hub.factory.tasks;
    let messages = outcome
        .and_then(|outcome| outcome.messages.as_deref())
        .unwrap_or_default();
    let prompt = hub.factory_flows.prompt_of(agent);
    if outcome.is_some_and(|turn| turn.failure.is_none()) {
        recover_items(hub, agent, messages, prompt.as_deref()).await;
    }
    if let Some(plan) = turn::wrote_plan(messages, prompt.as_deref()) {
        tasks
            .change(agent, |record| {
                if record.view.parent.is_none() {
                    record.view.plan = Some(plan);
                }
            })
            .await;
    }
    let (cancelled, failed) = match outcome.map(|outcome| outcome.failure.as_deref()) {
        Some(None) => (false, false),
        Some(Some(super::submit::STOPPED)) => (true, false),
        Some(Some(_)) | None => (false, true),
    };
    let summary = outcome
        .and_then(|outcome| outcome.said.as_deref())
        .and_then(summary_of);
    tasks
        .end_request(
            agent,
            |items| request_state(cancelled, failed, items),
            summary,
        )
        .await;
}

/// [`end`] for a turn that ended well with `messages`, its conversation as
/// copied back, having said `said`: for tests outside this module.
#[cfg(test)]
pub(in crate::event_loop) async fn end_well(
    hub: &AgentHub,
    agent: AgentId,
    messages: Vec<aura_model::Message>,
    said: &str,
) {
    let outcome = TurnOutcome {
        failure: None,
        messages: Some(messages),
        said: Some(said.to_string()),
    };
    end(hub, agent, Some(&outcome)).await;
}
