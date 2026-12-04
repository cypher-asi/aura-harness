//! The programmed agents' instances in the terminal UI: kept as the
//! session sends them, and looked up by AGENTS, MEMBERS and the merge
//! runner's panel. A programmed definition has no Start, Edit or Delete:
//! its behavior is code and only the app starts its instances.

use crate::app::App;
use crate::events::{ProgrammedAgent, ProgrammedInstance};

impl App {
    /// The programmed agents' running instances, as the session sent them.
    #[must_use]
    pub fn programmed_instances(&self) -> &[ProgrammedInstance] {
        &self.programmed
    }

    /// The instance of `agent` that serves channel `channel_id`: the merge
    /// runner of its repo, or the supervisor, which serves every channel.
    #[must_use]
    pub(crate) fn programmed_instance_in(
        &self,
        agent: ProgrammedAgent,
        channel_id: &str,
    ) -> Option<&ProgrammedInstance> {
        self.programmed.iter().find(|instance| {
            instance.agent == agent
                && (instance.channels.is_empty() && agent == ProgrammedAgent::Supervisor
                    || instance.channels.iter().any(|id| id == channel_id))
        })
    }

    /// The programmed agent the permanent agent `name` is, if it is one.
    #[must_use]
    pub(crate) fn programmed_definition(&self, name: &str) -> Option<ProgrammedAgent> {
        self.definitions
            .items
            .iter()
            .find(|definition| definition.name == name)
            .and_then(|definition| definition.programmed)
    }
}
