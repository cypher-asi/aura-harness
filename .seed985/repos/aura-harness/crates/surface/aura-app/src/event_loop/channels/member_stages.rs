//! Where each channel member is in the software factory, as the SWARM
//! tab shows it ([`AgentSummary::factory`]): its stage (assigned,
//! planning, building, shipping) and, for a member whose plan the hub
//! follows (a cloud member's), how many of the plan's steps are done.
//!
//! The rule is `channel_tasks`'s (`coordinator_view::member_stages`): the
//! followed plan counts only while it is the plan the flow builds, or the
//! last one when the flow names none. Only the flows' locks are taken,
//! briefly; nothing is read from disk. The plan's count carries the
//! share of its step under way as its row showed it last
//! ([`crate::event_loop::factory::step_work`]).

use super::*;
use crate::event_loop::factory::plan_row::BuiltPlan;
use crate::event_loop::factory::{Flows, Stage};
use crate::event_loop::plan_mode::view_of;
use crate::event_loop::tasks::PlanTasks;
use aura_ui::events::{FactoryStage, MemberFactoryView, StepShare};

/// Each member in the factory, by agent.
type Stages = HashMap<AgentId, MemberFactoryView>;

/// Fill the `factory` of every listed member of `summaries` that is in
/// the software factory.
pub(super) fn fill(hub: &AgentHub, summaries: &mut [ChannelSummary]) {
    let stages = stages_of(hub, summaries);
    if !stages.is_empty() {
        apply(&stages, summaries);
    }
}

/// Where each listed member of `summaries` is in the factory.
fn stages_of(hub: &AgentHub, summaries: &[ChannelSummary]) -> Stages {
    let flows = &hub.factory_flows;
    let mut stages = HashMap::new();
    for member in summaries.iter().flat_map(|c| c.members.iter()) {
        let Ok(agent) = AgentId::from_hex(&member.id) else {
            continue;
        };
        let Some(stage) = flows.stage_of(agent) else {
            continue;
        };
        let built = flows.progress.get(agent);
        let plan = flows
            .plan_of(agent)
            .or_else(|| built.as_ref().map(|built| built.path.clone()));
        let built = built.filter(|built| plan.as_deref() == Some(built.path.as_str()));
        let progress = built.as_ref().map(|built| built.plan.progress());
        let view = MemberFactoryView {
            stage: stage_view(stage),
            progress,
            step: built.and_then(|built| step_of(flows, agent, built)),
        };
        stages.insert(agent, view);
    }
    stages
}

/// The share of the step under way of `built`, the plan `agent` builds,
/// as its row showed it last.
fn step_of(flows: &Flows, agent: AgentId, built: BuiltPlan) -> Option<StepShare> {
    let view = view_of(&built.path, built.plan, &PlanTasks::default(), None);
    flows.step_work.last(agent, &view.path, &view.todos)
}

/// The UI's name for `stage`.
const fn stage_view(stage: Stage) -> FactoryStage {
    match stage {
        Stage::Assigned => FactoryStage::Assigned,
        Stage::Planning => FactoryStage::Planning,
        Stage::Reviewing => FactoryStage::Reviewing,
        Stage::Building => FactoryStage::Building,
        Stage::Shipping => FactoryStage::Shipping,
    }
}

/// Set each member's place in the factory from `stages`.
fn apply(stages: &Stages, summaries: &mut [ChannelSummary]) {
    for member in summaries.iter_mut().flat_map(|c| c.members.iter_mut()) {
        let Ok(agent) = AgentId::from_hex(&member.id) else {
            continue;
        };
        if let Some(view) = stages.get(&agent) {
            member.factory = Some(*view);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_member_in_the_factory_gets_its_stage_and_the_rest_none() {
        let agents = [1, 2].map(|n| AgentId::new([n; 32]));
        let row = |agent: AgentId| AgentSummary {
            id: agent.to_hex(),
            ..AgentSummary::default()
        };
        let mut members: Vec<AgentSummary> = agents.iter().copied().map(row).collect();
        members.push(AgentSummary::default());
        let mut summaries = vec![ChannelSummary {
            members,
            ..ChannelSummary::default()
        }];
        let building = MemberFactoryView {
            step: None,
            stage: stage_view(Stage::Building),
            progress: Some((2, 5)),
        };
        apply(&HashMap::from([(agents[0], building)]), &mut summaries);
        let members = &summaries[0].members;
        assert_eq!(members[0].factory, Some(building));
        assert_eq!(members[1].factory, None, "not in the factory");
        assert_eq!(members[2].factory, None, "a programmed row");
    }

    #[test]
    fn every_stage_has_its_ui_name() {
        let names = [
            Stage::Assigned,
            Stage::Planning,
            Stage::Reviewing,
            Stage::Building,
            Stage::Shipping,
        ]
        .map(|stage| stage_view(stage).label());
        assert_eq!(
            names,
            ["assigned", "planning", "reviewing", "building", "shipping"]
        );
    }
}
