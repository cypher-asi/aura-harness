use serde::{Deserialize, Serialize};

/// What SWARM shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwarmView {
    /// The live tree, a row an agent
    #[default]
    List,
    /// The machines, each with the agents in its slots, and wires from
    /// the machines of the agents that run others
    Graph,
}

impl SwarmView {
    /// Both, in the strip's order.
    pub const ALL: [Self; 2] = [Self::List, Self::Graph];

    /// The strip's label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::List => "List",
            Self::Graph => "Graph",
        }
    }
}
