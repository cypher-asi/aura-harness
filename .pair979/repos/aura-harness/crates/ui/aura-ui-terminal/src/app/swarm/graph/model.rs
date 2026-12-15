//! The open channel as boxes and slots: where each agent of the SWARM
//! tree runs, which machines' agents run which others', and how their
//! work reaches the target branch ([`super::pipeline`]). Pure: built from
//! the tree, a placement lookup, the queue runner and the merge queue
//! ([`GraphSources`]), so the grouping and every slot's state are tested
//! on their own.
//!
//! # Invariants
//!
//! - [`SwarmGraph::machines`] starts with this computer, even with no one
//!   on it; cloud machines follow in the tree order of their first agent;
//!   then the merge pipeline's boxes: branches, leaves, the runner and
//!   the target. With no queue known, the queue runner's own machine
//!   comes last.
//! - Every machine holds at least one slot: one that holds no agent gets
//!   a single [`SlotState::Empty`] slot.
//! - Slots keep the tree's order, so an agent comes after the agent that
//!   started it when both run on one machine.
//! - Each edge joins two different machines, once, parent machine first.

use super::super::tree::{NodeState, SwarmTree};
use crate::events::{InstancePlace, InstanceState};
use std::collections::HashMap;

/// Where an agent runs, as the app's placements say.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Place {
    /// On this computer
    #[default]
    Local,
    /// On a cloud machine
    Cloud {
        /// Hex id of the placed agent the machine is for: the agent
        /// itself, or the one that spawned it there
        root: String,
        /// The machine's name, when known
        machine: Option<String>,
        /// The machine's state (`ready`, `asleep`), when known
        status: Option<String>,
    },
}

/// What a box of the graph is: a machine, or a stop of the merge
/// pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MachineKind {
    /// This computer
    Local,
    /// A cloud machine of a placed agent
    Cloud,
    /// A branch an agent works on, with its entries in the merge queue
    Branch,
    /// A leaf of the queue's tree of checks: a worker on the runner's
    /// machine, never a machine of its own
    Leaf,
    /// The merge queue's cloud runner: the root of its tree, when it has
    /// one
    Runner,
    /// The merge queue testing on this computer
    Queue,
    /// The branch the queue lands on
    Target,
}

impl MachineKind {
    /// Whether agents run on it: this computer, or a cloud machine.
    #[must_use]
    pub const fn holds_agents(self) -> bool {
        matches!(self, Self::Local | Self::Cloud)
    }
}

/// How a slot stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    Working,
    Starting,
    Held,
    Failed,
    Idle,
    /// On the target branch
    Landed,
    /// No agent in it, or a stopped runner
    Empty,
}

impl SlotState {
    /// The word a slot shows for it.
    #[must_use]
    pub const fn word(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Starting => "starting",
            Self::Held => "held",
            Self::Failed => "failed",
            Self::Idle => "idle",
            Self::Landed => "landed",
            Self::Empty => "empty",
        }
    }

    /// The slot state of a tree node: waiting reads as starting, done as
    /// idle.
    #[must_use]
    pub const fn of_node(state: NodeState) -> Self {
        match state {
            NodeState::Working => Self::Working,
            NodeState::Starting | NodeState::Waiting => Self::Starting,
            NodeState::Held => Self::Held,
            NodeState::Failed => Self::Failed,
            NodeState::Done | NodeState::Idle => Self::Idle,
            NodeState::Archived => Self::Empty,
        }
    }

    /// The slot state of a programmed agent's instance.
    #[must_use]
    pub const fn of_instance(state: InstanceState) -> Self {
        match state {
            InstanceState::Running => Self::Working,
            InstanceState::Idle => Self::Idle,
            InstanceState::Stuck => Self::Failed,
            InstanceState::Stopped => Self::Empty,
        }
    }
}

/// What fills a slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotFill {
    /// The tree's node at this index
    Node(usize),
    /// The merge queue's runner, with what it does now
    Runner { line: String },
    /// An entry of the merge queue, with what its second row says
    Entry { id: String, line: String },
    /// The branch the queue lands on, with how it stands
    Target { line: String },
    /// Words only: a branch not in the queue yet
    Note { line: String },
    /// Nothing
    Empty,
}

impl SlotFill {
    /// Whether a click on it opens anything.
    #[must_use]
    pub const fn opens(&self) -> bool {
        !matches!(self, Self::Empty | Self::Note { .. })
    }
}

/// One agent on a machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub fill: SlotFill,
    /// Its code (`RUS3`), or empty
    pub code: String,
    /// The permanent agent it is an instance of, else its name
    pub who: String,
    pub state: SlotState,
    /// The word at its row's end, when it is not its state's (`testing`,
    /// `3m ago`)
    pub word: Option<String>,
    /// How deep it is under agents on the same machine: 0 for one whose
    /// parent runs elsewhere, or that has none
    pub depth: usize,
    /// The code of its parent, when that runs on another machine
    pub parent_code: Option<String>,
}

impl Slot {
    fn empty() -> Self {
        Self::of(SlotFill::Empty, SlotState::Empty)
    }

    /// A slot of `fill` in `state`, with no code, name or word yet.
    pub(super) const fn of(fill: SlotFill, state: SlotState) -> Self {
        Self {
            fill,
            code: String::new(),
            who: String::new(),
            state,
            word: None,
            depth: 0,
            parent_code: None,
        }
    }

    /// The word at its row's end.
    #[must_use]
    pub fn said(&self) -> &str {
        self.word.as_deref().unwrap_or_else(|| self.state.word())
    }
}

/// One machine and the agents on it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Machine {
    pub kind: MachineKind,
    /// Stable across rebuilds: `local`, `cloud:<root hex>` or
    /// `runner:<machine>`
    pub key: String,
    pub name: String,
    pub status: Option<String>,
    pub slots: Vec<Slot>,
}

impl Machine {
    pub(super) const fn new(kind: MachineKind, key: String, name: String) -> Self {
        Self {
            kind,
            key,
            name,
            status: None,
            slots: Vec::new(),
        }
    }
}

/// The merge queue's runner, as the app knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerSource {
    /// Its instance's code (`MRU1`)
    pub code: String,
    pub state: InstanceState,
    pub place: InstancePlace,
    /// The entry it lands now: its id, branch and agent label
    pub running: Option<(String, String, Option<String>)>,
    /// Entries waiting their turn
    pub queued: usize,
}

impl RunnerSource {
    /// What its slot's second row says: the merge it lands, else how many
    /// wait.
    #[must_use]
    pub fn line(&self) -> String {
        match &self.running {
            Some((id, branch, Some(agent))) => format!("{id} · {branch} · {agent}"),
            Some((id, branch, None)) => format!("{id} · {branch}"),
            None if self.queued > 0 => format!("{} queued", self.queued),
            None => "nothing to land".to_owned(),
        }
    }

    /// Its slot, saying `line` on its second row.
    pub(super) fn slot(&self, line: String) -> Slot {
        Slot {
            code: self.code.clone(),
            who: RUNNER_NAME.to_owned(),
            ..Slot::of(
                SlotFill::Runner { line },
                SlotState::of_instance(self.state),
            )
        }
    }
}

/// What the runner's slot is called.
pub const RUNNER_NAME: &str = "merge-runner";

/// What the graph is built from.
pub struct GraphSources<'a> {
    pub tree: &'a SwarmTree,
    /// Where the agent with this hex id runs
    pub place_of: &'a dyn Fn(&str) -> Place,
    pub runner: Option<RunnerSource>,
    /// The channel's merge queue, once known: what the pipeline is drawn
    /// from
    pub pipeline: Option<super::pipeline::PipelineSources<'a>>,
}

/// The open channel's machines and which run which, then the stops its
/// work passes on the way to the target branch.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwarmGraph {
    pub machines: Vec<Machine>,
    /// `(from, to)`, each once: a machine to one its agents run agents
    /// on, and each stop of the pipeline to the next
    pub edges: Vec<(usize, usize)>,
}

/// The key of the local machine.
pub const LOCAL_KEY: &str = "local";

/// What this computer is called.
pub const LOCAL_NAME: &str = "this computer";

impl SwarmGraph {
    /// The graph of `from`.
    #[must_use]
    pub fn build(from: &GraphSources<'_>) -> Self {
        let local = Machine::new(MachineKind::Local, LOCAL_KEY.into(), LOCAL_NAME.into());
        let mut graph = Self {
            machines: vec![local],
            edges: Vec::new(),
        };
        let machine_of = graph.place_nodes(from);
        graph.link(from.tree, &machine_of);
        match &from.pipeline {
            Some(pipeline) => {
                graph.add_pipeline(from.tree, &machine_of, from.runner.as_ref(), pipeline);
            }
            None => {
                if let Some(runner) = &from.runner {
                    graph.place_runner(runner);
                }
            }
        }
        for machine in &mut graph.machines {
            if machine.slots.is_empty() {
                machine.slots.push(Slot::empty());
            }
        }
        graph
    }

    /// Put every node of the tree in its machine's slots; returns each
    /// node's machine.
    fn place_nodes(&mut self, from: &GraphSources<'_>) -> Vec<usize> {
        let tree = from.tree;
        let mut by_key: HashMap<String, usize> = HashMap::from([(LOCAL_KEY.to_owned(), 0)]);
        let mut machine_of = Vec::with_capacity(tree.nodes.len());
        for (index, node) in tree.nodes.iter().enumerate() {
            let place = (from.place_of)(&node.id);
            let at = self.machine_for(&mut by_key, tree, &place);
            machine_of.push(at);
            let parent = node.parent.filter(|&p| p < index);
            let same = parent.filter(|&p| machine_of.get(p) == Some(&at));
            let depth = same.map_or(0, |p| self.depth_of(at, p) + 1);
            let parent_code = parent
                .filter(|_| same.is_none())
                .and_then(|p| tree.nodes.get(p))
                .map(|p| p.code.clone().unwrap_or_else(|| p.who.clone()));
            self.machines[at].slots.push(Slot {
                code: node.code.clone().unwrap_or_default(),
                who: node.who.clone(),
                depth,
                parent_code,
                ..Slot::of(SlotFill::Node(index), SlotState::of_node(node.state))
            });
        }
        machine_of
    }

    /// The depth of node `node`'s slot on machine `at`.
    fn depth_of(&self, at: usize, node: usize) -> usize {
        self.machines[at]
            .slots
            .iter()
            .find(|slot| slot.fill == SlotFill::Node(node))
            .map_or(0, |slot| slot.depth)
    }

    /// The machine `place` names, added when new.
    fn machine_for(
        &mut self,
        by_key: &mut HashMap<String, usize>,
        tree: &SwarmTree,
        place: &Place,
    ) -> usize {
        let Place::Cloud {
            root,
            machine,
            status,
        } = place
        else {
            return 0;
        };
        let key = format!("cloud:{root}");
        let at = *by_key.entry(key.clone()).or_insert_with(|| {
            let name = format!("cloud · {}", code_of(tree, root));
            self.machines
                .push(Machine::new(MachineKind::Cloud, key, name));
            self.machines.len() - 1
        });
        let found = &mut self.machines[at];
        if let Some(name) = machine.as_ref().filter(|name| !name.is_empty()) {
            if found.name.starts_with("cloud · ") {
                found.name.clone_from(name);
            }
        }
        if found.status.is_none() {
            found.status.clone_from(status);
        }
        at
    }

    /// One edge from each parent's machine to its child's, where the two
    /// differ.
    fn link(&mut self, tree: &SwarmTree, machine_of: &[usize]) {
        for (index, node) in tree.nodes.iter().enumerate() {
            let parent = node.parent.and_then(|p| machine_of.get(p));
            let (Some(&from), Some(&to)) = (parent, machine_of.get(index)) else {
                continue;
            };
            self.join(from, to);
        }
    }

    /// An edge from box `from` to box `to`, once, when the two differ.
    pub(super) fn join(&mut self, from: usize, to: usize) {
        if from != to && !self.edges.contains(&(from, to)) {
            self.edges.push((from, to));
        }
    }

    /// The runner's slot, with no queue known: on its own machine in the
    /// cloud, else on this computer.
    fn place_runner(&mut self, runner: &RunnerSource) {
        let slot = runner.slot(runner.line());
        match &runner.place {
            InstancePlace::Local => self.machines[0].slots.push(slot),
            InstancePlace::Cloud { machine } => {
                let key = format!("runner:{machine}");
                let mut found = Machine::new(MachineKind::Runner, key, machine.clone());
                found.status = Some(runner.state.label().to_owned());
                found.slots.push(slot);
                self.machines.push(found);
            }
        }
    }
}

/// The code of the node with hex id `id`, else a short form of the id.
fn code_of(tree: &SwarmTree, id: &str) -> String {
    tree.nodes
        .iter()
        .find(|node| node.id == id)
        .and_then(|node| node.code.clone())
        .unwrap_or_else(|| id.chars().take(8).collect())
}
