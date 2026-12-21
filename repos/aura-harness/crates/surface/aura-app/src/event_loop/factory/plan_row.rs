//! The plan row of a member the software factory builds for: the plan
//! under its chat, with how many of its steps are done and where the
//! factory stands with it (`plan · building`).
//!
//! A local member's plan file follows its todo list as its turn runs
//! (`agent_events`), so its row is read from the file. A cloud member's
//! plan is on its machine, whose file nothing updates as it works, so the
//! hub keeps the plan it builds ([`PlanProgress`]): taken from its
//! `create_plan` call the moment the call saves it (`written`), or from
//! the planning turn's call as it ends, or from the machine's text, then
//! following each todo list the machine streams and each turn's
//! `todo_write` calls. That copy is the cloud row's truth; it is laid
//! over what is read from the machine ([`with_progress`]), so a stale
//! file never puts the row back to 0/N. Each time it moves it is shown in
//! the TASKS tab of the agent on screen in the member's project folder
//! too, as a local member's plan is, so the channel's tasks panel follows
//! its steps.
//!
//! While a step runs, its finished sub-work moves the row too: the share
//! of the step under way ([`super::step_work`]) rides on it as
//! [`PlanView::step`], sent again as the share moves
//! ([`sub_work_moved`]), so a long step does not look stuck.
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

/// A reconnect may deliver the node's current list before the machine
/// read returns. Keep that snapshot scoped to the restored plan path.
#[derive(Debug, Default)]
struct Tracked {
    built: Option<BuiltPlan>,
    waiting: Option<(String, Vec<TodoItem>)>,
}

/// The plan each cloud member builds, or built last. Kept until the
/// member's next build starts, so its row and `channel_tasks` show where
/// the last one ended.
#[derive(Debug, Default)]
pub(crate) struct PlanProgress {
    plans: Mutex<HashMap<AgentId, Tracked>>,
    /// The `create_plan` calls of cloud turns under way ([`written`])
    pub(crate) calls: written::PlanCalls,
}

impl PlanProgress {
    fn plans(&self) -> MutexGuard<'_, HashMap<AgentId, Tracked>> {
        self.plans.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// `agent` builds `plan`, at `path`, from now on.
    pub(crate) fn start(&self, agent: AgentId, path: &str, plan: PlanFile) {
        let built = BuiltPlan {
            path: path.to_string(),
            plan,
        };
        self.plans().insert(
            agent,
            Tracked {
                built: Some(built),
                waiting: None,
            },
        );
    }

    /// `agent`'s todo list is `items` now: its plan's steps follow it.
    /// Returns whether a step changed.
    fn follow(&self, agent: AgentId, path: Option<String>, items: &[TodoItem]) -> bool {
        let mut plans = self.plans();
        let tracked = plans.entry(agent).or_default();
        if let Some(built) = &mut tracked.built {
            return built.plan.follow_todos(items);
        }
        if let Some(path) = path {
            tracked.waiting = Some((path, items.to_vec()));
        }
        false
    }

    /// Never replace a live plan that started during the machine read.
    fn adopt(&self, agent: AgentId, path: String, mut plan: PlanFile) {
        let mut plans = self.plans();
        let tracked = plans.entry(agent).or_default();
        if tracked.built.is_some() {
            return;
        }
        if let Some((_, items)) = tracked.waiting.take().filter(|(at, _)| *at == path) {
            plan.follow_todos(&items);
        }
        tracked.built = Some(BuiltPlan { path, plan });
    }

    /// Forget every plan, as a new process starts.
    #[cfg(test)]
    pub(crate) fn forget_all(&self) {
        self.plans().clear();
    }

    /// The plan `agent` builds, or built last.
    pub(crate) fn get(&self, agent: AgentId) -> Option<BuiltPlan> {
        self.plans().get(&agent)?.built.clone()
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

/// Whether the flow builds `agent`'s plan now, so its sub-work counts.
pub(crate) fn follows_sub_work(flows: &Flows, agent: AgentId) -> bool {
    builds(flows.stage(agent))
}

/// `view`, the row of the plan `agent` builds, with the share of its
/// step under way; and whether that share moved since the last look.
pub(crate) fn with_step(flows: &Flows, agent: AgentId, mut view: PlanView) -> (PlanView, bool) {
    let (step, moved) = flows.step_work.share(agent, &view.path, &view.todos);
    view.step = step;
    (view, moved)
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
    Some(with_step(flows, agent, row_of(built, flows.stage(agent))).0)
}

/// Cloud member `agent`'s machine streamed its todo list, `items`: while
/// it builds, its plan's steps follow it, its items that are none of
/// them count as the sub-work of the step under way, and its row shows
/// both.
pub(crate) async fn todos_updated(
    hub: &AgentHub,
    ui: &AgentUi,
    agent: AgentId,
    items: &[TodoItem],
) {
    let flows = &hub.factory_flows;
    if !builds(flows.stage(agent)) {
        return;
    }
    let followed = flows.progress.follow(agent, flows.plan_of(agent), items);
    let Some(built) = flows.progress.get(agent) else {
        return;
    };
    let view = row_of(built, flows.stage(agent));
    flows.step_work.note_todos(agent, &view.todos, items);
    let (view, shared) = with_step(flows, agent, view);
    if followed || shared {
        show_on_board(hub, agent, &view).await;
        ui.send(UiCommand::SetPlan(Some(view))).await;
        crate::event_loop::channels::send_channels(hub).await;
    }
}

/// A helper task cloud member `agent` handed out finished: show its row
/// again if the share of its step under way moved, on the board, under
/// its chat and in SWARM.
pub(crate) async fn sub_work_moved(hub: &AgentHub, agent: AgentId) {
    let flows = &hub.factory_flows;
    let Some(built) = flows
        .progress
        .get(agent)
        .filter(|_| builds(flows.stage(agent)))
    else {
        return;
    };
    let (view, shared) = with_step(flows, agent, row_of(built, flows.stage(agent)));
    if !shared {
        return;
    }
    show_on_board(hub, agent, &view).await;
    let ui = AgentUi::new(hub.commands().clone(), agent);
    ui.send(UiCommand::SetPlan(Some(view))).await;
    crate::event_loop::channels::send_channels(hub).await;
}

/// A `create_plan` call of cloud member `agent`'s turn saved `plan` at
/// `path` ([`written`]): while the member is in the flow, that is the plan
/// its row tracks from now on, whether the turn goes on to build it or
/// ends to have it built; its row shows it at once.
pub(crate) async fn plan_written(hub: &AgentHub, agent: AgentId, path: &str, plan: PlanFile) {
    let flows = &hub.factory_flows;
    if flows.stage(agent).is_none() {
        return;
    }
    flows.progress.start(agent, path, plan);
    let Some(view) = tracked_view(flows, agent) else {
        return;
    };
    show_on_board(hub, agent, &view).await;
    let ui = AgentUi::new(hub.commands().clone(), agent);
    ui.send(UiCommand::SetPlan(Some(view))).await;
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
    let view = with_step(&state.hub.factory_flows, agent, row_of(built, after)).0;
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
    Some(with_step(&state.hub.factory_flows, agent, view).0)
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
        flows.progress.adopt(agent, path, plan);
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
mod written;
