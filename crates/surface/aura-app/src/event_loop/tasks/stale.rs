//! The startup cleanup: settling, once per run and workspace, the tasks
//! an earlier run left stale.
//!
//! Stale are the tasks left running with their turn gone, and the
//! requests left open that a newer request of the same agent followed.
//! Each one's items are checked against the evidence there is:
//!
//! - the inbox reports, which the items carry as their proof
//!   ([`TodoProof::Reported`]), and the agent's newest request, whose list
//!   may have been proved since;
//! - the merge queue's history: an item reported with a branch that has
//!   landed since is proved by that landing ([`Landed`]).
//!
//! A task whose every item is proved is done; any other is closed, never
//! done, its unfinished items cancelled. The agent's newest request is no
//! leftover: it stays open while work is left, as a turn's end leaves it.

use super::*;
use aura_ui::events::TodoProof;
use tracing::info;

/// Finished entries of a queue's history read for the cleanup.
const HISTORY_READ: usize = 2_000;

/// The branches that landed on a repo's target, each with its merge
/// commit.
#[derive(Debug, Default, Clone)]
pub(crate) struct Landed(HashMap<String, String>);

impl Landed {
    /// The landings of `entries`, newest first: a branch landed more than
    /// once keeps its newest merge.
    pub(crate) fn of(entries: impl IntoIterator<Item = (String, String)>) -> Self {
        let mut landed = HashMap::new();
        for (branch, merge) in entries {
            landed.entry(branch).or_insert(merge);
        }
        Self(landed)
    }

    /// What landed in the repo of `workspace`, from its merge queue's file
    /// and history; nothing when it has no queue or can't be read (logged).
    pub(crate) async fn in_repo_of(workspace: &Path) -> Self {
        let Ok(repo) = aura_exec_merge_queue::RepoPaths::of(workspace).await else {
            return Self::default();
        };
        let store = aura_exec_merge_queue::QueueStore::new(repo.queue_dir());
        let read = tokio::task::spawn_blocking(move || store.landed(HISTORY_READ)).await;
        match read {
            Ok(Ok(entries)) => Self::of(
                entries
                    .into_iter()
                    .filter_map(|entry| Some((entry.branch, entry.merged?))),
            ),
            Ok(Err(error)) => {
                warn!(workspace = %workspace.display(), %error, "Could not read the merge queue's history");
                Self::default()
            }
            Err(error) => {
                warn!(workspace = %workspace.display(), %error, "Could not read the merge queue's history");
                Self::default()
            }
        }
    }

    /// Prove `item` by the landing of a branch it was reported with.
    /// Returns whether it changed.
    fn prove(&self, item: &mut TodoView) -> bool {
        let Some(TodoProof::Reported { pushed }) = &item.proof else {
            return false;
        };
        let Some(merge) = pushed.iter().find_map(|branch| self.0.get(branch)) else {
            return false;
        };
        item.proof = Some(TodoProof::Landed {
            merge: merge.clone(),
        });
        true
    }
}

/// How many stale tasks the cleanup settled, each way.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct Cleanup {
    /// Proved done
    pub done: usize,
    /// Closed, with nothing to prove them done
    pub closed: usize,
}

/// Settle the stale tasks among `records`, the tasks kept in `dir`, newest
/// first, as of `now`: those of ids in `live` are worked on now and left
/// be. Saves each one it changed; returns how many went each way.
pub(super) fn clean_up(
    dir: &Path,
    records: &mut [TaskRecord],
    live: &HashSet<&str>,
    landed: &Landed,
    now: u64,
) -> Cleanup {
    let mut cleanup = Cleanup::default();
    let mut newest: HashMap<String, Vec<TodoView>> = HashMap::new();
    for record in records.iter_mut() {
        if live.contains(record.view.id.as_str()) {
            continue;
        }
        let proved = prove_all(&mut record.view.items, landed);
        let is_request = record.view.parent.is_none();
        let first = is_request && !newest.contains_key(&record.view.agent_id);
        if first {
            newest.insert(record.view.agent_id.clone(), record.view.items.clone());
        }
        let changed = match record.view.state {
            TaskState::Running if first => {
                record.view.state = left_running(&record.view.items);
                true
            }
            TaskState::Running => settle(record, newest.get(&record.view.agent_id)),
            TaskState::Open if !first && is_request => {
                settle(record, newest.get(&record.view.agent_id))
            }
            _ => proved,
        };
        if !changed {
            continue;
        }
        match record.view.state {
            TaskState::Completed => cleanup.done += 1,
            TaskState::Closed => cleanup.closed += 1,
            _ => {}
        }
        record.view.updated_ms = now;
        super::board::keep(dir, record);
    }
    if cleanup != Cleanup::default() {
        info!(
            dir = %dir.display(),
            done = cleanup.done,
            closed = cleanup.closed,
            "Startup cleanup settled the stale tasks"
        );
    }
    cleanup
}

/// Prove each of `items` that a landing proves; returns whether any was.
fn prove_all(items: &mut [TodoView], landed: &Landed) -> bool {
    let mut proved = false;
    for item in items {
        proved |= landed.prove(item);
    }
    proved
}

/// Settle the stale `record`: an item proved done in `newest`, its agent's
/// newest request's list, is done here too; the unfinished ones are
/// cancelled; it is done when every item is proved, else closed.
fn settle(record: &mut TaskRecord, newest: Option<&Vec<TodoView>>) -> bool {
    if let Some(newest) = newest {
        prove_from(&mut record.view.items, newest);
    }
    close_unfinished(&mut record.view.items);
    record.view.state = settled(&record.view.items);
    true
}

/// Give each of `items` the proof of the same item (its text and agent)
/// proved done in `newer`.
pub(super) fn prove_from(items: &mut [TodoView], newer: &[TodoView]) {
    for item in items.iter_mut().filter(|item| !item.is_done()) {
        let same = newer.iter().find(|newer| {
            newer.is_done() && newer.content == item.content && newer.assignee == item.assignee
        });
        if let Some(same) = same {
            item.state = TodoState::Completed;
            item.proof.clone_from(&same.proof);
        }
    }
}

/// Cancel each of `items` not closed yet: it is no longer tracked.
pub(super) fn close_unfinished(items: &mut [TodoView]) {
    for item in items.iter_mut().filter(|item| !item.state.is_closed()) {
        item.state = TodoState::Cancelled;
    }
}
