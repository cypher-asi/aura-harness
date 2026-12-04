//! What the SWARM tab shows, worked out from what the app already holds
//! of the open channel: its members, its archived members, its merge
//! queue and the project's tasks. Pure: no `App`, so the levels and their
//! order are tested on their own.
//!
//! The swarm is four levels, from the bottom up: the archived agents,
//! the active agents, the merge runner, and the branch the runner lands
//! on (main). Work flows up: an agent's task becomes a merge on the
//! runner, which becomes a commit on main.
//!
//! # Invariants
//!
//! - Objects are in level order, bottom up, and each object's parent is
//!   an object of the level right above its own.
//! - System members (the merge runner, the supervisor) and subagents are
//!   never agents here: the runner has its own level, and a subagent's
//!   work is its parent's.
//! - At most [`ARCHIVED_SHOWN`] archived agents are objects, the newest;
//!   one more object counts the rest.

use super::slots::SwarmSlot;
use crate::events::{
    AgentSummary, ChannelSummary, MergeEntryView, MergeQueueView, MergeStateView, TaskView,
};

/// Archived agents shown as objects of their own; the rest are counted.
pub const ARCHIVED_SHOWN: usize = 12;

/// A level of the swarm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Archived,
    Active,
    Runner,
    Main,
}

impl Level {
    /// Every level, from the bottom up.
    pub const BOTTOM_UP: [Self; 4] = [Self::Archived, Self::Active, Self::Runner, Self::Main];

    /// Its name, as the level's label shows it.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Archived => "ARCHIVED",
            Self::Active => "ACTIVE",
            Self::Runner => "RUNNER",
            Self::Main => "MAIN",
        }
    }

    /// The level right above, where its objects' work goes.
    #[must_use]
    pub const fn above(self) -> Option<Self> {
        match self {
            Self::Archived => Some(Self::Active),
            Self::Active => Some(Self::Runner),
            Self::Runner => Some(Self::Main),
            Self::Main => None,
        }
    }
}

/// Which object it is, kept across rebuilds.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ObjectKey {
    /// The branch merges land on
    Main,
    /// The merge runner of the channel's queue
    Runner,
    /// An agent, by hex id
    Agent(String),
    /// The archived agents not shown, counted
    MoreArchived,
}

/// How an object stands, which its frame and dot show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// Waiting for work, or done with it
    Idle,
    /// Working
    Busy,
    /// Stopped by an error, or held
    Failing,
    /// Archived
    Gone,
}

/// One box of the swarm.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmObject {
    pub key: ObjectKey,
    pub level: Level,
    /// First line: the agent's name, `merge-runner`, the branch's name
    pub title: String,
    /// Second line: what it is doing, in a few words
    pub subtitle: String,
    pub standing: Standing,
    /// The object its work goes to, one level up
    pub parent: Option<ObjectKey>,
    /// The work in it, in the order shown (`slots`)
    pub slots: Vec<SwarmSlot>,
}

/// The swarm of the open channel, its objects bottom up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SwarmModel {
    pub objects: Vec<SwarmObject>,
    /// Archived agents, those shown and those counted
    pub archived: usize,
}

/// What the swarm is built from.
pub struct SwarmSources<'a> {
    pub channel: &'a ChannelSummary,
    pub queue: Option<&'a MergeQueueView>,
    pub tasks: &'a [TaskView],
    /// The hex id of the agent a merge entry's agent label (its code or
    /// name) is, when known
    pub agent_of: &'a dyn Fn(&str) -> Option<String>,
}

impl SwarmModel {
    /// The swarm of `from`'s channel.
    #[must_use]
    pub fn build(from: &SwarmSources<'_>) -> Self {
        let active = active_agents(from.channel);
        let coordinator = active
            .iter()
            .find(|agent| agent.id == from.channel.coordinator_id)
            .map(|agent| ObjectKey::Agent(agent.id.clone()));
        let mut objects = archived_objects(from.channel, coordinator.as_ref());
        objects.extend(active.iter().map(|agent| active_object(agent, from.tasks)));
        objects.push(runner_object(from.queue));
        objects.push(main_object(from.queue));
        super::slots::fill(&mut objects, from);
        let archived = archived_members(from.channel).len();
        Self { objects, archived }
    }

    /// The objects of `level`, in the order they are laid out.
    pub fn level(&self, level: Level) -> impl Iterator<Item = &SwarmObject> {
        self.objects
            .iter()
            .filter(move |object| object.level == level)
    }

    /// The object `key`, if the swarm has it.
    #[must_use]
    pub fn object(&self, key: &ObjectKey) -> Option<&SwarmObject> {
        self.objects.iter().find(|object| object.key == *key)
    }
}

/// The channel's working members: top level, no system member.
fn active_agents(channel: &ChannelSummary) -> Vec<&AgentSummary> {
    channel
        .members
        .iter()
        .filter(|agent| agent.depth == 0 && agent.system.is_none())
        .collect()
}

/// The newest [`ARCHIVED_SHOWN`] archived members, oldest first so the
/// level reads left to right in the order they finished, then the count
/// of the rest. Each hands its work to `coordinator`, which handed it
/// out and gathered it.
fn archived_objects(channel: &ChannelSummary, coordinator: Option<&ObjectKey>) -> Vec<SwarmObject> {
    let archived = archived_members(channel);
    let hidden = archived.len().saturating_sub(ARCHIVED_SHOWN);
    let mut objects: Vec<SwarmObject> = archived[hidden..]
        .iter()
        .map(|agent| SwarmObject {
            key: ObjectKey::Agent(agent.id.clone()),
            level: Level::Archived,
            title: agent_title(agent),
            subtitle: agent.title.clone().unwrap_or_else(|| "archived".into()),
            standing: Standing::Gone,
            parent: coordinator.cloned(),
            slots: Vec::new(),
        })
        .collect();
    if hidden > 0 {
        objects.insert(
            0,
            SwarmObject {
                key: ObjectKey::MoreArchived,
                level: Level::Archived,
                title: format!("+{hidden} archived"),
                subtitle: "older members".into(),
                standing: Standing::Gone,
                parent: coordinator.cloned(),
                slots: Vec::new(),
            },
        );
    }
    objects
}

/// The channel's archived members, the oldest first; no system member.
fn archived_members(channel: &ChannelSummary) -> Vec<&AgentSummary> {
    channel
        .archived_members
        .iter()
        .filter(|agent| agent.system.is_none())
        .collect()
}

fn active_object(agent: &AgentSummary, tasks: &[TaskView]) -> SwarmObject {
    let open = tasks
        .iter()
        .filter(|task| task.agent_id == agent.id && !task.state.is_closed())
        .count();
    let standing = if agent.error.is_some() {
        Standing::Failing
    } else if agent.running {
        Standing::Busy
    } else {
        Standing::Idle
    };
    let doing = match (standing, open) {
        (Standing::Failing, _) => "stopped".to_string(),
        (_, 0) if agent.running => "working".to_string(),
        (_, 0) => "idle".to_string(),
        (_, 1) => "1 task".to_string(),
        (_, n) => format!("{n} tasks"),
    };
    let subtitle = match agent.code.as_deref() {
        Some(code) => format!("{code} · {doing}"),
        None => doing,
    };
    SwarmObject {
        key: ObjectKey::Agent(agent.id.clone()),
        level: Level::Active,
        title: agent_title(agent),
        subtitle,
        standing,
        parent: Some(ObjectKey::Runner),
        slots: Vec::new(),
    }
}

fn runner_object(queue: Option<&MergeQueueView>) -> SwarmObject {
    let (subtitle, standing) = match queue {
        None => ("no queue yet".to_string(), Standing::Idle),
        Some(queue) => {
            let count = |state| count(&queue.entries, state);
            let (running, queued) = (
                count(MergeStateView::Running),
                count(MergeStateView::Queued),
            );
            let standing = if queue.paused.is_some() || queue.broken.is_some() {
                Standing::Failing
            } else if running > 0 {
                Standing::Busy
            } else {
                Standing::Idle
            };
            let subtitle = match (running, queued) {
                (0, 0) => "idle".to_string(),
                (running, queued) => format!("{running} running · {queued} queued"),
            };
            (subtitle, standing)
        }
    };
    SwarmObject {
        key: ObjectKey::Runner,
        level: Level::Runner,
        title: "merge-runner".into(),
        subtitle,
        standing,
        parent: Some(ObjectKey::Main),
        slots: Vec::new(),
    }
}

fn main_object(queue: Option<&MergeQueueView>) -> SwarmObject {
    let (title, subtitle, standing) = match queue {
        None => ("main".to_string(), String::new(), Standing::Idle),
        Some(queue) => {
            let merged = count(&queue.entries, MergeStateView::Merged);
            let landed = match merged {
                1 => "1 landed".to_string(),
                n => format!("{n} landed"),
            };
            let standing = if queue.broken.is_some() {
                Standing::Failing
            } else {
                Standing::Idle
            };
            let target = if queue.target.is_empty() {
                "main".to_string()
            } else {
                queue.target.clone()
            };
            (target, landed, standing)
        }
    };
    SwarmObject {
        key: ObjectKey::Main,
        level: Level::Main,
        title,
        subtitle,
        standing,
        parent: None,
        slots: Vec::new(),
    }
}

fn count(entries: &[MergeEntryView], state: MergeStateView) -> usize {
    entries.iter().filter(|entry| entry.state == state).count()
}

/// An agent's name, as its object's first line.
fn agent_title(agent: &AgentSummary) -> String {
    if agent.name.is_empty() {
        agent.code.clone().unwrap_or_else(|| "agent".into())
    } else {
        agent.name.clone()
    }
}

#[cfg(test)]
pub(crate) mod tests;
