//! SWARM's graph: how the tree's agents group into machines and slots,
//! how the machines are laid out, and the graph in the app.

pub(crate) mod app;
mod layout;
mod model;

use super::super::tree::tests::{by_code, channel};
use super::super::tree::{AgentLive, SwarmTree, TreeSources};
use super::model::{GraphSources, Place, RunnerSource, SwarmGraph};
use crate::events::{AgentSummary, ChannelSummary};
use std::collections::HashMap;

/// What the app knows live: the running flag is working.
fn live(member: &AgentSummary) -> AgentLive {
    AgentLive {
        working: member.running,
        ..AgentLive::default()
    }
}

/// The tree of `channel`.
pub(super) fn tree_of(channel: &ChannelSummary) -> SwarmTree {
    SwarmTree::build(&TreeSources {
        channel,
        queue: None,
        now: 0,
        agent_of: &by_code,
        live: &live,
    })
}

/// A cloud place on `root`'s machine, named `machine`.
pub(super) fn cloud(root: &str, machine: Option<&str>) -> Place {
    Place::Cloud {
        root: root.into(),
        machine: machine.map(str::to_owned),
        status: Some("ready".into()),
    }
}

/// The graph of the test channel (`tree::tests::channel`) with each agent
/// in `places` there and the rest on this computer.
pub(super) fn graph_with(places: &[(&str, Place)], runner: Option<RunnerSource>) -> SwarmGraph {
    let tree = tree_of(&channel());
    let places: HashMap<&str, Place> = places.iter().cloned().collect();
    let place_of = |id: &str| places.get(id).cloned().unwrap_or_default();
    SwarmGraph::build(&GraphSources {
        tree: &tree,
        place_of: &place_of,
        runner,
    })
}

/// `r1` (with its subagent `s1`) and `r3` (with `s2`) on machines of
/// their own: the coordinator `co`, the lead `le` and `r2` stay here.
pub(super) fn split_places() -> Vec<(&'static str, Place)> {
    vec![
        ("r1", cloud("r1", Some("aura-r1-0001"))),
        ("s1", cloud("r1", Some("aura-r1-0001"))),
        ("r3", cloud("r3", None)),
        ("s2", cloud("r3", None)),
    ]
}
