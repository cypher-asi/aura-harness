//! The slots of the swarm's objects: the work in each, as it moves up.
//! A task sits in the agent doing it; once pushed, its merge waits and
//! runs on the runner; once landed, it is a commit on main. A merge that
//! failed goes back to its agent, whose work it is to fix.
//!
//! # Invariants
//!
//! - A slot's key is the same wherever it is, so a front end can see it
//!   move: a task by its id, a merge by its entry's id (the same entry
//!   while it waits, runs, lands or fails).
//! - A slot is in at most one object; a superseded merge is in none.
//! - Within an object, slots are in the order they are shown: what runs
//!   first, then what waits, oldest first; main's commits newest first.

use super::model::{Level, ObjectKey, SwarmObject, SwarmSources};
use crate::events::{MergeEntryView, MergeStateView, TaskState, TaskView};
use std::cmp::Reverse;

/// Slots an object shows; more are counted on a row of their own.
pub const SLOTS_SHOWN: usize = 3;

/// Which piece of work a slot is.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum SlotKey {
    /// A task, by id
    Task(String),
    /// A merge of the channel's queue, by entry id: queued, running,
    /// landed (a commit on main) or failed
    Entry(String),
}

/// How a slot's work stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotState {
    /// Being worked on, or tested
    Running,
    /// Waiting its turn
    Waiting,
    /// Landed on main
    Merged,
    /// Failed, back with its agent
    Failed,
}

/// One piece of work in an object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwarmSlot {
    pub key: SlotKey,
    /// What it is: a task's title, `q12 aura/fix`, `9f8e7d6 aura/fix`
    pub label: String,
    pub state: SlotState,
    /// Hex id of the agent whose work it is, when known
    pub owner: Option<String>,
}

/// Put each open task, and each merge of the queue, in the object it is
/// at now.
pub(super) fn fill(objects: &mut [SwarmObject], from: &SwarmSources<'_>) {
    let entries: &[MergeEntryView] = from.queue.map_or(&[], |queue| &queue.entries);
    let owner_of = |entry: &MergeEntryView| entry.agent.as_deref().and_then(from.agent_of);
    for object in objects.iter_mut() {
        object.slots = match (&object.key, object.level) {
            (ObjectKey::Agent(id), Level::Active) => {
                agent_slots(id, from.tasks, entries, &owner_of)
            }
            (ObjectKey::Runner, _) => runner_slots(entries, &owner_of),
            (ObjectKey::Main, _) => main_slots(entries, &owner_of),
            _ => Vec::new(),
        };
    }
}

/// An agent's failed merges, then its open tasks, running first and the
/// newest next.
fn agent_slots(
    id: &str,
    tasks: &[TaskView],
    entries: &[MergeEntryView],
    owner_of: &dyn Fn(&MergeEntryView) -> Option<String>,
) -> Vec<SwarmSlot> {
    let mut slots: Vec<SwarmSlot> = entries
        .iter()
        .filter(|entry| entry.state == MergeStateView::Failed)
        .filter(|entry| owner_of(entry).as_deref() == Some(id))
        .map(|entry| entry_slot(entry, SlotState::Failed, owner_of))
        .collect();
    let mut open: Vec<&TaskView> = tasks
        .iter()
        .filter(|task| task.agent_id == id && !task.state.is_closed())
        .collect();
    open.sort_by_key(|task| (task.state != TaskState::Running, Reverse(task.updated_ms)));
    slots.extend(open.into_iter().map(|task| SwarmSlot {
        key: SlotKey::Task(task.id.clone()),
        label: task.title.lines().next().unwrap_or("").to_string(),
        state: if task.state == TaskState::Running {
            SlotState::Running
        } else {
            SlotState::Waiting
        },
        owner: Some(task.agent_id.clone()),
    }));
    slots
}

/// The merges running, oldest started first, then those waiting, oldest
/// queued first.
fn runner_slots(
    entries: &[MergeEntryView],
    owner_of: &dyn Fn(&MergeEntryView) -> Option<String>,
) -> Vec<SwarmSlot> {
    let mut open: Vec<&MergeEntryView> = entries
        .iter()
        .filter(|entry| {
            matches!(
                entry.state,
                MergeStateView::Running | MergeStateView::Queued
            )
        })
        .collect();
    open.sort_by(|a, b| {
        let waits = |entry: &MergeEntryView| entry.state == MergeStateView::Queued;
        (waits(a), &a.started_at, &a.queued_at).cmp(&(waits(b), &b.started_at, &b.queued_at))
    });
    open.into_iter()
        .map(|entry| {
            let state = if entry.state == MergeStateView::Running {
                SlotState::Running
            } else {
                SlotState::Waiting
            };
            entry_slot(entry, state, owner_of)
        })
        .collect()
}

/// The merges landed, the newest first.
fn main_slots(
    entries: &[MergeEntryView],
    owner_of: &dyn Fn(&MergeEntryView) -> Option<String>,
) -> Vec<SwarmSlot> {
    let mut merged: Vec<&MergeEntryView> = entries
        .iter()
        .filter(|entry| entry.state == MergeStateView::Merged)
        .collect();
    merged.sort_by_key(|entry| Reverse(entry.finished_at.as_deref().unwrap_or(entry.changed())));
    merged
        .into_iter()
        .map(|entry| SwarmSlot {
            label: format!(
                "{} {}",
                entry.merged.as_deref().unwrap_or(&entry.head),
                entry.branch
            ),
            ..entry_slot(entry, SlotState::Merged, owner_of)
        })
        .collect()
}

fn entry_slot(
    entry: &MergeEntryView,
    state: SlotState,
    owner_of: &dyn Fn(&MergeEntryView) -> Option<String>,
) -> SwarmSlot {
    SwarmSlot {
        key: SlotKey::Entry(entry.id.clone()),
        label: format!("{} {}", entry.id, entry.branch),
        state,
        owner: owner_of(entry),
    }
}
