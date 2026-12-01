//! QUEUE's lines about its finished history, under the hold: when it was
//! last cleared, and the link that clears it; and what it says while it
//! shows no merge.
//!
//! ```text
//!   History cleared by the user 5 minutes ago
//!   Clear the history
//! ```
//!
//! The link shows only while there are finished merges to clear; the app
//! asks to confirm before it sends the clear (`app::CLEAR_HISTORY`).

use super::Marks;
use crate::app::CLEAR_HISTORY;
use crate::components::{parse_time, relative_time, relative_time_changes, Info, Value};
use crate::events::{queue_action_url, MergeQueueView};

/// The last clear, if one, and the link that clears the history while
/// there is one to clear.
pub(super) fn history_lines(info: &mut Info<'_>, queue: &MergeQueueView, marks: &mut Marks<'_>) {
    if queue.target.trim().is_empty() {
        return;
    }
    if let Some(cleared) = &queue.cleared {
        let when = parse_time(&cleared.at).map(|time| {
            if let Some(next) = relative_time_changes(&time, &marks.look.now) {
                marks.due_in(next);
            }
            relative_time(&time, &marks.look.now)
        });
        let line = match when {
            Some(when) => format!("History cleared by {} {when}", cleared.by),
            None => format!("History cleared by {}", cleared.by),
        };
        info.text(&line, Value::Plain);
    }
    if queue.has_history() {
        let hovered = marks.next_hovered();
        let line = info.link("Clear the history", hovered);
        marks
            .links
            .push((line, queue_action_url(CLEAR_HISTORY, None)));
    }
}

/// What QUEUE says while it shows no merge: none queued yet, or none
/// since the history was cleared. The target branch goes unnamed while
/// unknown.
pub(super) fn no_merges(queue: Option<&MergeQueueView>) -> String {
    let into = queue
        .map(|queue| queue.target.trim())
        .filter(|target| !target.is_empty())
        .map_or_else(
            || "its target branch".to_string(),
            |target| format!("`{target}`"),
        );
    let none = match queue.and_then(|queue| queue.cleared.as_ref()) {
        Some(_) => "No merges since the history was cleared",
        None => "No merges yet",
    };
    format!(
        "{none}. Every push from an agent of this channel lands here and merges into {into} \
         one at a time."
    )
}
