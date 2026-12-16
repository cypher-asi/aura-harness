//! A QUEUE entry's details modal, long enough to scroll.

use super::*;

/// Open `#c1` with one failed merge whose output runs past the screen,
/// and show it in the details modal.
pub(super) fn fill_entry_modal(app: &mut App) {
    app.open_channel_by_id("c1");
    let excerpt: String = (0..ROWS).map(|n| format!("output line {n:02}\n")).collect();
    let entry = crate::events::MergeEntryView {
        id: "q1".to_string(),
        branch: "aura/long-output".to_string(),
        state: crate::events::MergeStateView::Failed,
        queued_at: "2024-01-02T10:00:00Z".to_string(),
        failure_excerpt: Some(excerpt),
        ..crate::events::MergeEntryView::default()
    };
    let queue = crate::events::MergeQueueView {
        target: "main".to_string(),
        entries: vec![entry],
        ..crate::events::MergeQueueView::default()
    };
    app.process_command(UiCommand::Channel(ChannelCommand::SetMergeQueue {
        channel_id: "c1".to_string(),
        queue,
    }));
    app.open_entry_modal("q1");
}
