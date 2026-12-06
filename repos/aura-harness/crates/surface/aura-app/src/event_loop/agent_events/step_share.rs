//! The share of the step under way of the plan a local agent builds
//! ([`crate::event_loop::factory::step_work`]): the helper tasks its turn
//! hands out are followed as their calls stream, and one finishing that
//! moves the share shows the plan row again, on the task board, under
//! the chat and in SWARM.
//!
//! A local plan takes the agent's extra todo items in as steps
//! (`sync_todo_list`), so only helper tasks move it within a step.

use super::*;
use aura_ui::events::PlanView;

impl UiCommandSink {
    /// The tracker of the hub the agent is on, while it builds a plan.
    fn step_work_hub(&self) -> Option<std::sync::Arc<crate::event_loop::AgentHub>> {
        self.plan.building.as_ref()?;
        self.plan.hub.hub()
    }

    /// Tool call `id` of tool `name` started.
    pub(super) fn helper_started(&self, id: &str, name: &str) {
        if let Some(hub) = self.step_work_hub() {
            let work = &hub.factory_flows.step_work;
            work.call_started(self.plan.agent, id, name);
        }
    }

    /// Tool call `id` has `input` so far.
    pub(super) fn helper_input(&self, id: &str, input: &str) {
        if let Some(hub) = self.step_work_hub() {
            let work = &hub.factory_flows.step_work;
            work.call_input(self.plan.agent, id, input);
        }
    }

    /// Tool call `id` ended, `ok` or failed: a helper task finishing
    /// moves the plan row when it moves the share of its step.
    pub(super) async fn helper_ended(&self, id: &str, ok: bool) {
        let Some(hub) = self.step_work_hub() else {
            return;
        };
        if !hub
            .factory_flows
            .step_work
            .call_ended(self.plan.agent, id, ok)
        {
            return;
        }
        let Some(path) = &self.plan.building else {
            return;
        };
        let Some(view) = plan_view(&self.plan.workspace, path) else {
            return;
        };
        let (view, moved) = self.stepped(self.staged(view));
        if !moved {
            return;
        }
        self.plan
            .tasks
            .show_plan(&self.plan.workspace, view.clone())
            .await;
        self.ui.send_if_shown(UiCommand::SetPlan(Some(view))).await;
        crate::event_loop::channels::send_channels(&hub).await;
    }

    /// The turn's stream started over: its open calls get no result.
    pub(super) fn helpers_dropped(&self) {
        if let Some(hub) = self.step_work_hub() {
            hub.factory_flows.step_work.drop_open(self.plan.agent);
        }
    }

    /// `view`, the plan being built, with the share of its step under
    /// way; and whether that moved since the last look.
    pub(super) fn stepped(&self, view: PlanView) -> (PlanView, bool) {
        match self.step_work_hub() {
            Some(hub) => crate::event_loop::factory::plan_row::with_step(
                &hub.factory_flows,
                self.plan.agent,
                view,
            ),
            None => (view, false),
        }
    }
}
