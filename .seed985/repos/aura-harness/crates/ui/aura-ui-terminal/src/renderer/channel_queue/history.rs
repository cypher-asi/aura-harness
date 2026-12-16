//! What QUEUE says of its history while it shows no merge: when it was
//! last cleared, and where merges come from.
//!
//! ```text
//!     Merges into main                                  ⏸
//!     History cleared by the user 5 minutes ago
//!     No merges since the history was cleared. Every push …
//! ```
//!
//! The button that clears the history is on the target's row (see
//! `target`), while there are finished merges to clear.

use crate::components::{parse_time, relative_time, relative_time_changes};
use crate::events::MergeQueueView;
use chrono::{DateTime, Local};
use std::time::Duration;

/// Who last cleared the history and when, if anyone did, read at `now`;
/// and how long until the time reads otherwise.
pub(super) fn cleared(
    queue: &MergeQueueView,
    now: DateTime<Local>,
) -> (Option<String>, Option<Duration>) {
    let Some(cleared) = &queue.cleared else {
        return (None, None);
    };
    let Some(time) = parse_time(&cleared.at) else {
        return (Some(format!("History cleared by {}", cleared.by)), None);
    };
    let when = relative_time(&time, &now);
    let line = format!("History cleared by {} {when}", cleared.by);
    (Some(line), relative_time_changes(&time, &now))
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
