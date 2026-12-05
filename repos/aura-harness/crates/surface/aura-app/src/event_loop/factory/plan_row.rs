//! The plan row of a member the software factory builds for: the plan
//! under its chat, with how many of its steps are done and where the
//! factory stands with it (`plan · building`).
//!
//! A local member's plan file follows its todo list as its turn runs
//! (`agent_events`), so its row is read from the file. A cloud member's
//! plan is on its machine, whose file nothing updates as it works, so the
//! hub keeps the plan it builds ([`PlanProgress`]): taken from the
//! planning turn's `create_plan` call, or from the machine's text, then
//! following each todo list the machine streams and each turn's
//! `todo_write` calls. That copy is the cloud row's truth; it is laid
//! over what is read from the machine ([`with_progress`]), so a stale
//! file never puts the row back to 0/N. Each time it moves it is shown in
//! the TASKS tab of the agent on screen in the member's project folder
//! too, as a local member's plan is, so the channel's tasks panel follows
//! its steps.
//!
//! The row is sent again each time the flow's stage moves
//! ([`stage_moved`]). While the member is in the flow the row stays, at
//! N/N while it ships; once the flow ends a finished plan leaves the
//! strip, as a local plan does.

use super::flow::{Flows, Stage};
use crate::event_loop::agent_events::AgentUi;
use crate::event_loop::handlers::system_message;
use crate::event_loop::plan_mode::{plan_view, send_plan_of, view_of};
use crate::event_loop::subagents::{lock, AgentHub};
use crate::event_loop::tasks::PlanTasks;
use crate::event_loop::LoopState;
use aura_core_types::AgentId;
use aura_exec_tools::plan_tools::{todo_items, PlanFile};
use aura_exec_tools::todo::TodoItem;
use aura_ui::events::PlanView;
use aura_ui::UiCommand;
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// A plan a member builds: its workspace-relative path and the plan,
/// with its todos' statuses as the member's todo list last had them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BuiltPlan {
    pub path: String,
    pub plan: PlanFile,
}

/// The plan each cloud member builds, or built last. Kept until the
/// member's next build starts, so its row and `channel_tasks` show where
/// the last one ended.
#[derive(Debug, Default)]
pub(crate) struct PlanProgress {
    plans: Mutex<HashMap<AgentId, BuiltPlan>>,
}

impl PlanProgress {
    fn plans(&self) -> MutexGuard<'_, HashMap<AgentId, BuiltPlan>> {
        self.plans.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `agent` builds `plan`, at `path`, from now on.
    pub(crate) fn start(&self, agent: AgentId, path: &str, plan: PlanFile) {
        let built = BuiltPlan {
            path: path.to_string(),
            plan,
        };
        self.plans().insert(agent, built);
    }

    /// `agent`'s todo list is `items` now: its plan's steps follow it.
    /// Returns whether a step changed.
    pub(crate) fn follow(&self, agent: AgentId, items: &[TodoItem]) -> bool {
        self.plans()
            .get_mut(&agent)
            .is_some_and(|built| built.plan.follow_todos(items))
    }

    /// Forget every plan, as a new process starts.
    #[cfg(test)]
    pub(crate) fn forget_all(&self) {
        self.plans().clear();
    }

    /// The plan `agent` builds, or built last.
    pub(crate) fn get(&self, agent: AgentId) -> Option<BuiltPlan> {
        self.plans().get(&agent).cloned()
    }
}

/// What the row says of `stage`: `Building`, which it shows lowercased.
pub(crate) fn stage_label(stage: Stage) -> String {
    format!("{stage:?}")
}

/// Whether the flow at `stage` builds the plan: its steps move then.
const fn builds(stage: Option<Stage>) -> bool {
    matches!(stage, Some(Stage::Building | Stage::Shipping))
}

/// `view` with where the factory stands with `agent`'s work, if it does.
pub(crate) fn with_stage(flows: Option<&Flows>, agent: AgentId, mut view: PlanView) -> PlanView {
    view.stage = flows.and_then(|flows| flows.stage(agent)).map(stage_label);
    view
}

/// `built` as its row shows it, with `stage`.
fn row_of(built: BuiltPlan, stage: Option<Stage>) -> PlanView {
    let mut view = view_of(&built.path, built.plan, &PlanTasks::default(), None);
    view.stage = stage.map(stage_label);
    view
}

/// The row of the plan cloud member `agent` builds, with its stage.
pub(crate) fn tracked_view(flows: &Flows, agent: AgentId) -> Option<PlanView> {
    let built = flows.progress.get(agent)?;
    Some(row_of(built, flows.stage(agent)))
}

/// Cloud member `agent`'s machine streamed its todo list, `items`: while
/// it builds, its plan's steps follow it, and its row shows them.
pub(crate) async fn todos_updated(
    hub: &AgentHub,
    ui: &AgentUi,
    agent: AgentId,
    items: &[TodoItem],
) {
    if !builds(hub.factory_flows.stage(agent)) || !hub.factory_flows.progress.follow(agent, items) {
        return;
    }
    if let Some(view) = tracked_view(&hub.factory_flows, agent) {
        show_on_board(hub, agent, &view).await;
        ui.send(UiCommand::SetPlan(Some(view))).await;
    }
}

/// Show `view`, the plan cloud member `agent` builds, in the TASKS tab of
/// the agent on screen in its project folder, as a local member's plan
/// shows as it moves: the channel's tasks panel follows its steps too.
async fn show_on_board(hub: &AgentHub, agent: AgentId, view: &PlanView) {
    let folder = lock(&hub.registry).project_folder(agent);
    if let Some(folder) = folder {
        hub.factory.tasks.show_plan(&folder, view.clone()).await;
    }
}

/// A cloud turn of `agent` that built its plan made `items` its todo
/// list (read from its conversation, in case the stream lost some).
pub(crate) fn follow_turn(
    flows: &Flows,
    agent: AgentId,
    before: Option<Stage>,
    items: &[TodoItem],
) {
    if builds(before) {
        flows.progress.follow(agent, items);
    }
}

/// `agent`'s turn moved the flow from `before` to where it is now: show
/// its row as it stands. A `cloud` member's comes from the plan the hub
/// keeps; a local one's from its plan file. Once the flow ends, a
/// finished plan leaves the row.
pub(crate) async fn stage_moved(
    state: &LoopState<'_>,
    agent: AgentId,
    before: Option<Stage>,
    cloud: bool,
) {
    let after = state.hub.factory_flows.stage(agent);
    if after == before || !(builds(before) || builds(after)) {
        return;
    }
    let ui = AgentUi::new(state.commands.clone(), agent);
    if !cloud {
        match local_view(state, agent, after) {
            Some(view) => ui.send(UiCommand::SetPlan(Some(view))).await,
            None => send_plan_of(state, agent).await,
        }
        return;
    }
    let Some(built) = state.hub.factory_flows.progress.get(agent) else {
        return;
    };
    let (closed, total) = built.plan.progress();
    let name = built.plan.meta.name.clone();
    let view = row_of(built, after);
    show_on_board(&state.hub, agent, &view).await;
    if after.is_none() && total > 0 && closed == total {
        ui.send(system_message(format!("Plan complete: {name}")))
            .await;
        ui.send(UiCommand::SetPlan(None)).await;
        return;
    }
    ui.send(UiCommand::SetPlan(Some(view))).await;
}

/// A local member's row while the flow builds its plan, read from the
/// plan file; `None` once it no longer does.
fn local_view(state: &LoopState<'_>, agent: AgentId, stage: Option<Stage>) -> Option<PlanView> {
    let stage = stage.filter(|stage| builds(Some(*stage)))?;
    let path = state.hub.factory_flows.plan_of(agent)?;
    let workspace = state.idle.get(&agent)?.kernel.agent_workspace();
    let mut view = plan_view(&workspace, &path)?;
    view.stage = Some(stage_label(stage));
    Some(view)
}

/// Cloud member `agent`'s plans as read on its machine (`plans`, path and
/// text), with the plan it builds laid over its file: that plan's steps
/// as the hub follows them. A member the flow builds for but the hub
/// keeps no plan of (the app restarted since) takes it from the
/// machine's text.
pub(crate) fn with_progress(
    flows: &Flows,
    agent: AgentId,
    mut plans: Vec<(String, String)>,
) -> Vec<(String, String)> {
    let progress = &flows.progress;
    if progress.get(agent).is_none() {
        adopt(flows, agent, &plans);
    }
    let Some(built) = progress.get(agent) else {
        return plans;
    };
    let steps = todo_items(&built.plan);
    for (path, text) in &mut plans {
        if *path != built.path {
            continue;
        }
        if let Ok(mut plan) = PlanFile::parse(text) {
            if plan.follow_todos(&steps) {
                *text = plan.render();
            }
        }
    }
    plans
}

/// A cloud agent's plans as read on its machine (`plans`, path and text),
/// each with its steps as the todo list `lists` holds for its path left
/// them: its record's ([`recorded_plan_lists`]). Nothing on the machine
/// moves a plan file's steps, so without this every plan there reads 0/N
/// however far the agent got.
///
/// [`recorded_plan_lists`]: crate::record_loader::recorded_plan_lists
pub(crate) fn with_recorded(
    mut plans: Vec<(String, String)>,
    lists: &HashMap<String, Vec<TodoItem>>,
) -> Vec<(String, String)> {
    for (path, text) in &mut plans {
        let Some(list) = lists.get(path.as_str()) else {
            continue;
        };
        if let Ok(mut plan) = PlanFile::parse(text) {
            if plan.follow_todos(list) {
                *text = plan.render();
            }
        }
    }
    plans
}

/// Keep the plan the flow says `agent` builds, read from `plans`.
fn adopt(flows: &Flows, agent: AgentId, plans: &[(String, String)]) {
    let Some(path) = flows.plan_of(agent) else {
        return;
    };
    let found = plans
        .iter()
        .find(|(at, _)| *at == path)
        .and_then(|(_, text)| PlanFile::parse(text).ok());
    if let Some(plan) = found {
        flows.progress.start(agent, &path, plan);
    }
}

/// The plan strip of cloud member `agent`, read from its machine as
/// `strip`: while the flow builds its plan, that plan with its stage,
/// even with every step done; otherwise `strip` with the stage, if any.
pub(crate) fn staged_strip(
    flows: &Flows,
    agent: AgentId,
    strip: Option<PlanView>,
) -> Option<PlanView> {
    if builds(flows.stage(agent)) {
        if let Some(view) = tracked_view(flows, agent) {
            return Some(view);
        }
    }
    strip.map(|view| with_stage(Some(flows), agent, view))
}

#[cfg(test)]
mod tests;
