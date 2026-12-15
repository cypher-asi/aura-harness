//! The merges the to-do drawer lists beside the items of the agent on
//! screen: each merge is the merge queue's own work, owned by its runner
//! (MQ), and never enters an agent's `todo_write` list. They come from the
//! open channel's queue: in the channel's chat its own merges (the
//! entries pushed from it), in a member's chat that member's. A merge
//! waiting or under test is open; one that finished in the last
//! [`MERGE_HISTORY`] sits under the history row.

use super::App;
use crate::components::parse_time;
use crate::events::{MergeEntryView, MergeStateView};
use chrono::Local;
use std::time::{Duration, Instant};

/// How long a finished merge stays in the drawer's history, in seconds.
pub(crate) const MERGE_HISTORY: i64 = 24 * 3600;
/// How often a merge under test in the drawer is drawn again.
const MERGE_TICK: Duration = Duration::from_secs(1);

/// What a row of the drawer opens when clicked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TodoHit {
    /// An item, by its id on the list when known, with the agent it was
    /// given to
    Item {
        id: Option<String>,
        assignee: Option<String>,
    },
    /// A merge, by its entry's id: the merge runner's panel at its run
    Merge(String),
}

impl TodoHit {
    /// What a click on `todo`'s rows opens.
    pub(crate) fn item(todo: &crate::events::TodoView) -> Self {
        Self::Item {
            id: todo.id.clone(),
            assignee: todo.assignee.clone(),
        }
    }
}

/// Whether `entry` still waits or runs.
pub(crate) const fn merge_is_open(entry: &MergeEntryView) -> bool {
    matches!(
        entry.state,
        MergeStateView::Queued | MergeStateView::Running
    )
}

impl App {
    /// The merges the drawer lists for the agent on screen, oldest
    /// queued first: the open ones and those finished in the last
    /// [`MERGE_HISTORY`]. None outside a channel or before its queue came.
    #[must_use]
    pub(crate) fn todo_merges(&self) -> Vec<&MergeEntryView> {
        let (Some(channel), Some(queue)) = (self.open_channel(), self.open_channel_queue()) else {
            return Vec::new();
        };
        let member = self.member_chat().map(|member| member.id.as_str());
        let now = Local::now();
        let recent = |entry: &MergeEntryView| {
            let finished = entry.finished_at.as_deref().and_then(parse_time);
            finished.is_some_and(|at| (now - at).num_seconds() < MERGE_HISTORY)
        };
        let ours = |entry: &MergeEntryView| match member {
            Some(id) => {
                let agent = entry.agent.as_deref();
                agent
                    .and_then(|label| self.agent_link_target(label))
                    .as_deref()
                    == Some(id)
            }
            None => entry.channel.as_deref() == Some(channel.id.as_str()),
        };
        queue
            .entries
            .iter()
            .rev()
            .filter(|entry| ours(entry) && (merge_is_open(entry) || recent(entry)))
            .collect()
    }

    /// Whether the drawer has a merge still open for the agent on screen.
    #[must_use]
    pub(crate) fn has_open_merges(&self) -> bool {
        self.todo_merges().into_iter().any(merge_is_open)
    }

    /// Note whether the drawer drew a merge under test this frame: its
    /// time moves, so the screen is drawn again a second later.
    pub(crate) fn note_todo_merge_running(&mut self, running: bool) {
        self.todo_drawer.merge_due = running.then(|| Instant::now() + MERGE_TICK);
    }

    /// Whether a merge under test in the drawer reads differently by now,
    /// so the screen is drawn again.
    pub(in crate::app) fn take_todo_merge_due(&mut self) -> bool {
        let due = self
            .todo_drawer
            .merge_due
            .is_some_and(|due| Instant::now() >= due);
        if due {
            self.todo_drawer.merge_due = None;
        }
        due
    }
}
