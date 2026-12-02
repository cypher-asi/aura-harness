//! What each of the agents panel's sections counts on its heading row.

use super::{AgentsTab, App};

impl App {
    /// How many items section `tab` lists, for its heading: channels,
    /// agents, permanent agents, workflows, integrations, benchmarks or
    /// archived agents.
    pub(crate) fn section_count(&self, tab: AgentsTab) -> usize {
        match tab {
            AgentsTab::Channels => self.channels().len(),
            AgentsTab::Projects => self.agents.len(),
            AgentsTab::Roster => self.definitions.items.len(),
            AgentsTab::Workflows => self.workflows.len(),
            AgentsTab::Integrations => self.integrations.len(),
            AgentsTab::Bench => self.bench.benches.len(),
            AgentsTab::Archive => self.archived.items.len(),
        }
    }
}
