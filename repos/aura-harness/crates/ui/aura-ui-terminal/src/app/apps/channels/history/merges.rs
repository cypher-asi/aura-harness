//! The merges that landed in the open channel's queue, on HISTORY.
//!
//! Each merged entry of the channel's merge queue (QUEUE's) is an item
//! dated by when it finished, else when it last changed, else when it
//! was queued, so it sits under the day it landed on beside the user's
//! messages. Queued, running, failed and superseded entries are QUEUE's
//! alone. Picking one opens the entry in full over the chat, as its
//! QUEUE row does.

use super::{HistoryItem, HistoryKind};
use crate::app::App;
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView};

/// What HISTORY shows of a landed merge beyond its branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LandedMerge {
    /// Its entry in the queue (`q17`), opened when it is picked
    pub entry: String,
    /// The branch it landed on
    pub target: String,
    /// The agent that pushed it, when known
    pub agent: Option<String>,
}

/// What a landed merge's first row says before its branch.
const LANDED: &str = "Landed";

/// The landed merges of `queue`, newest first, as HISTORY items.
pub(super) fn landed_items(queue: &MergeQueueView) -> Vec<HistoryItem> {
    let mut items: Vec<HistoryItem> = (queue.entries.iter())
        .filter(|entry| entry.state == MergeStateView::Merged)
        .map(|entry| landed_item(entry, &queue.target))
        .collect();
    items.sort_by_key(|item| std::cmp::Reverse(item.at_ms));
    items
}

/// `entry`, merged into `target`, as an item.
fn landed_item(entry: &MergeEntryView, target: &str) -> HistoryItem {
    HistoryItem {
        seq: 0,
        kind: HistoryKind::Merge,
        planner: None,
        text: format!("{LANDED} {}", entry.branch),
        summary: None,
        at_ms: landed_at_ms(entry),
        landed: Some(LandedMerge {
            entry: entry.id.clone(),
            target: target.to_string(),
            agent: entry.agent.clone(),
        }),
    }
}

/// When `entry` landed, in Unix milliseconds: when it finished, else
/// when it last changed, else when it was queued; `0`, an unknown day,
/// when none of them parses.
fn landed_at_ms(entry: &MergeEntryView) -> u64 {
    [
        entry.finished_at.as_deref(),
        entry.changed_at.as_deref(),
        Some(entry.queued_at.as_str()),
    ]
    .into_iter()
    .flatten()
    .find_map(|at| chrono::DateTime::parse_from_rfc3339(at.trim()).ok())
    .and_then(|at| u64::try_from(at.timestamp_millis()).ok())
    .unwrap_or(0)
}

impl App {
    /// The landed merges of the open channel's queue, newest first; none
    /// before the session sent the queue.
    pub(super) fn landed_merges(&self) -> Vec<HistoryItem> {
        self.open_channel_queue()
            .map(landed_items)
            .unwrap_or_default()
    }

    /// Open the queue entry of `item`, a landed merge, over the chat.
    pub(super) fn open_landed_merge(&mut self, item: &HistoryItem) {
        if let Some(landed) = &item.landed {
            self.open_merge_entry(&landed.entry);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str, state: MergeStateView, finished_at: Option<&str>) -> MergeEntryView {
        MergeEntryView {
            id: id.to_string(),
            branch: format!("aura/{id}"),
            state,
            queued_at: "2025-01-02T08:00:00Z".to_string(),
            finished_at: finished_at.map(str::to_string),
            agent: Some("RUS3".to_string()),
            ..MergeEntryView::default()
        }
    }

    #[test]
    fn only_merged_entries_are_listed_newest_landed_first() {
        let queue = MergeQueueView {
            target: "main".to_string(),
            entries: vec![
                entry("q1", MergeStateView::Merged, Some("2025-01-02T09:00:00Z")),
                entry("q2", MergeStateView::Failed, Some("2025-01-02T10:00:00Z")),
                entry("q3", MergeStateView::Merged, Some("2025-01-02T11:00:00Z")),
                entry("q4", MergeStateView::Queued, None),
                entry("q5", MergeStateView::Running, None),
                entry("q6", MergeStateView::Superseded, None),
            ],
            ..MergeQueueView::default()
        };
        let items = landed_items(&queue);
        let texts: Vec<&str> = items.iter().map(|item| item.text.as_str()).collect();
        assert_eq!(texts, ["Landed aura/q3", "Landed aura/q1"]);
        assert!(items.iter().all(|item| item.kind == HistoryKind::Merge));
        let landed = items[0].landed.as_ref().expect("a landed merge");
        assert_eq!(landed.entry, "q3");
        assert_eq!(landed.target, "main");
        assert_eq!(landed.agent.as_deref(), Some("RUS3"));
    }

    #[test]
    fn a_merge_is_dated_by_when_it_finished_else_when_it_was_queued() {
        let finished = entry("q1", MergeStateView::Merged, Some("2025-01-02T09:00:00Z"));
        assert_eq!(landed_at_ms(&finished), 1_735_808_400_000);
        let unfinished = entry("q2", MergeStateView::Merged, None);
        assert_eq!(landed_at_ms(&unfinished), 1_735_804_800_000);
        let mut unknown = entry("q3", MergeStateView::Merged, Some("soon"));
        unknown.queued_at = String::new();
        assert_eq!(landed_at_ms(&unknown), 0);
    }
}
