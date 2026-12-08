//! The startup cleanup: settling, once per run and workspace, the tasks
//! an earlier run left stale.
//!
//! Stale are the tasks left running with their turn gone, the requests
//! left open that a newer request of the same agent followed, and the
//! requests an earlier rule settled as done without evidence. Each one's
//! items are checked against the evidence there is:
//!
//! - the inbox reports, which the items carry as their proof
//!   ([`TodoProof::Reported`], [`TodoProof::Shipped`] once it pushed
//!   code), and the agent's newest request, whose list may have been
//!   proved since;
//! - the merge queue's history: an item shipped with a branch that has
//!   landed since records that landing ([`Landed`]);
//! - an item marked completed in a request whose turn ended well (it is
//!   open or was completed, not failed or stopped) is proved by that
//!   ([`TodoProof::Marked`]); one marked in a turn cut off is not.
//!
//! A request a newer one followed is closed, never done, its unfinished
//! items closed (one dropped on purpose stays cancelled). Any other is done
//! only when it has items and every one is proved, else closed. The
//! agent's newest open request is no leftover: it stays open.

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

    /// Record on `item` the landing of a branch it was shipped with.
    /// Returns whether it changed.
    fn prove(&self, item: &mut TodoView) -> bool {
        let Some(proof) = &item.proof else {
            return false;
        };
        let shipped = proof.shipped();
        let Some(merge) = shipped.iter().find_map(|branch| self.0.get(branch)) else {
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
        let first = record.view.parent.is_none() && !newest.contains_key(&record.view.agent_id);
        if first {
            newest.insert(record.view.agent_id.clone(), record.view.items.clone());
        }
        let newest_items = newest.get(&record.view.agent_id).map(Vec::as_slice);
        let changed = settle_stale(record, first, newest_items) || proved;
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

/// Settle `record` if it is stale; `first` when it is its agent's newest
/// request, whose list is `newest`. Returns whether it changed.
fn settle_stale(record: &mut TaskRecord, first: bool, newest: Option<&[TodoView]>) -> bool {
    let view = &mut record.view;
    let is_request = view.parent.is_none();
    let newest = newest.unwrap_or_default();
    match view.state {
        // The newest request's turn was cut off: settled as it would have
        // ended, with nothing its turn marked counting as proof.
        TaskState::Running if first => {
            view.state = left_running(&view.items);
            true
        }
        // An older request: a newer one took its place.
        TaskState::Running if is_request => {
            prove_from(&mut view.items, newest);
            close_unfinished(&mut view.items);
            view.state = TaskState::Closed;
            true
        }
        // A handed task whose turn was cut off: done only if proved.
        TaskState::Running => {
            prove_from(&mut view.items, newest);
            close_unfinished(&mut view.items);
            view.state = settled(&view.items);
            true
        }
        TaskState::Open if is_request && !first => {
            super::superseded::settle(view, newest, view.updated_ms);
            true
        }
        // Its turn ended well: what it marked completed counts.
        TaskState::Open if is_request => prove_marked(&mut view.items),
        // Settled as done by an earlier rule: done only if proved now.
        TaskState::Completed if is_request => {
            let proved = prove_marked(&mut view.items);
            let state = settled(&view.items);
            let changed = proved || state != view.state;
            view.state = state;
            if state != TaskState::Completed {
                view.completed_ms = None;
            }
            changed
        }
        _ => false,
    }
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

/// Close each of `items` not finished yet: it is no longer tracked, and
/// was not dropped on purpose.
pub(super) fn close_unfinished(items: &mut [TodoView]) {
    for item in items.iter_mut().filter(|item| !item.state.is_closed()) {
        item.state = TodoState::Closed;
    }
}
