//! The panel's `RECENT` section: what the runner did lately, read off
//! the queue's entries (each one's queueing, start and end, by their
//! times), oldest first, so it lasts across restarts with no log of its
//! own.

use super::title;
use crate::components::{Info, Value};
use crate::events::{MergeEntryView, MergeQueueView, MergeStateView};
use chrono::{DateTime, Local};

/// Things the section lists, the newest.
pub(super) const RECENT: usize = 12;

/// A time as the section says it: `19:23`, local.
pub(super) fn clock(at: &str) -> Option<String> {
    let at = DateTime::parse_from_rfc3339(at).ok()?;
    Some(at.with_timezone(&Local).format("%H:%M").to_string())
}

/// How `entry` ended, as a line and its look; `None` while it is open.
pub(super) fn ending(entry: &MergeEntryView) -> Option<(String, Value)> {
    let first = |text: Option<&str>| {
        text.and_then(|text| text.lines().next())
            .unwrap_or_default()
            .to_string()
    };
    let said = match entry.state {
        MergeStateView::Merged => {
            let sha: String = entry
                .merged
                .as_deref()
                .unwrap_or_default()
                .chars()
                .take(7)
                .collect();
            (format!("landed {sha}").trim_end().to_string(), Value::Plain)
        }
        MergeStateView::Failed => (
            format!("failed: {}", first(entry.detail.as_deref())),
            Value::Error,
        ),
        MergeStateView::Superseded => ("replaced by a newer push".to_string(), Value::Quiet),
        MergeStateView::Queued | MergeStateView::Running => return None,
    };
    Some(said)
}

/// What happened to each entry, by time: `(when, text, look)`.
fn happenings(queue: &MergeQueueView) -> Vec<(DateTime<chrono::FixedOffset>, String, Value)> {
    let mut all = Vec::new();
    let mut at = |time: Option<&str>, text: String, kind: Value| {
        if let Some(time) = time.and_then(|time| DateTime::parse_from_rfc3339(time).ok()) {
            all.push((time, text, kind));
        }
    };
    for entry in &queue.entries {
        let name = format!("{} {}", entry.id, title(entry));
        let by = entry
            .agent
            .as_deref()
            .map(|agent| format!(" by {agent}"))
            .unwrap_or_default();
        at(
            Some(&entry.queued_at),
            format!("{name} queued{by}"),
            Value::Quiet,
        );
        if entry.started_at.is_some() {
            let on = entry
                .tested_on
                .as_deref()
                .map(|place| format!(" on {place}"))
                .unwrap_or_default();
            at(
                entry.started_at.as_deref(),
                format!("{name} started testing{on}"),
                Value::Plain,
            );
        }
        if let Some((text, kind)) = ending(entry) {
            at(entry.finished_at.as_deref(), format!("{name} {text}"), kind);
        }
    }
    all.sort_by_key(|(time, ..)| *time);
    all
}

/// Add the section: the newest [`RECENT`] things, oldest first.
pub(super) fn recent_section(info: &mut Info<'_>, queue: &MergeQueueView) {
    let all = happenings(queue);
    if all.is_empty() {
        return;
    }
    info.blank();
    info.section("RECENT", None);
    let skip = all.len().saturating_sub(RECENT);
    for (time, text, kind) in all.into_iter().skip(skip) {
        let clock = time.with_timezone(&Local).format("%H:%M");
        info.text(&format!("{clock}  {text}"), kind);
    }
}
