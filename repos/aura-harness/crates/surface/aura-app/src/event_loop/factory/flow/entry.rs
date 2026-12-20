//! Ways into the flow besides a new task that plans first: a member
//! that decides to plan ([`Flows::replan`]), and work that follows on
//! from what a member did ([`Flows::build_on`]).

use super::{locked, AgentId, Flows, Stage};

impl Flows {
    /// `agent` put itself in plan mode: its task plans from here, so the
    /// plan its turn writes is built right after, or reviewed when its
    /// work is plan-only. Whatever it was building is planned again.
    pub(crate) fn replan(&self, agent: AgentId) {
        let before = self.stages().insert(agent, Stage::Planning);
        if before == Some(Stage::Reviewing) {
            self.review_changed();
        }
    }

    /// Work that follows on from what `agent` did starts, handed to it by
    /// its coordinator. In no flow, it builds at once with no plan, and
    /// its build is shipped and reported as a planned one is. A task
    /// being built or shipped takes the work in. Returns whether the
    /// agent builds; `false` when its task is still to be planned, which
    /// then plans this work too, or its plan waits for the user's review,
    /// which this work revises: only the user starts that build.
    pub(crate) fn build_on(&self, agent: AgentId) -> bool {
        let before = self.stages().get(&agent).copied();
        match before {
            None => {
                self.stages().insert(agent, Stage::Building);
                locked(&self.handed_out).insert(agent);
                // It is no longer done: its pending archive is off.
                self.take_finished(agent);
                true
            }
            Some(Stage::Building | Stage::Shipping) => true,
            Some(Stage::Assigned | Stage::Planning | Stage::Reviewing) => false,
        }
    }
}
