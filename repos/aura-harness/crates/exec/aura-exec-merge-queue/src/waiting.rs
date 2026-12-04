//! What each open entry of a queue waits for, in one plain sentence: the
//! line the QUEUE tab shows under an entry's state, and the coordinator's
//! `queue_status` reads as `waiting_for`.
//!
//! The first that fits says it: under test (on the cloud runner or
//! here), parked behind a broken target, held by hand, held by the
//! queue, its branch waiting out its failures, or its place in line.
//!
//! The line is [`run_order`]: the one order the queue runs its waiting
//! entries in. What each entry waits behind, IN FLIGHT's places and the
//! estimates of when each starts all read it, so they agree with each
//! other and with what the queue claims next.

use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::processor::QueuePage;
use crate::report::HoldKind;
use crate::state::QueueState;
use chrono::{DateTime, Utc};
use std::collections::HashMap;

/// What each waiting or running entry of `page` waits for at `now`, on
/// a queue merging into `target`. Finished entries have none.
#[must_use]
pub fn waits(page: &QueuePage, target: &str, now: DateTime<Utc>) -> HashMap<EntryId, String> {
    let state = QueueState {
        entries: page.entries.clone(),
        ..QueueState::default()
    };
    let running: Vec<&EntryId> = page
        .entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Running)
        .map(|entry| &entry.id)
        .collect();
    let line: Vec<&EntryId> = run_order(page, now).iter().map(|e| &e.id).collect();
    let mut said = HashMap::new();
    for entry in &page.entries {
        let why = match entry.status {
            MergeStatus::Running => Some(under_test(entry).to_string()),
            MergeStatus::Queued => held(page, &state, entry, target, now).or_else(|| {
                let place = line.iter().position(|id| **id == entry.id)?;
                Some(in_line(&line[..place], &running))
            }),
            MergeStatus::Merged | MergeStatus::Failed => None,
        };
        if let Some(why) = why {
            said.insert(entry.id.clone(), why);
        }
    }
    said
}

/// The waiting entries of `page` in the order the queue runs them at
/// `now`, the next first: queued, not parked behind a broken target and
/// not of a branch waiting out its failures, in the queue's own order,
/// as [`QueueState::claim_batch`] takes them. Splitting a failed batch
/// puts its entries back in their places, so it leaves this order as it
/// was; only running one next, queuing one again and a new push change
/// it. A hold of the whole queue holds the line, not its order.
#[must_use]
pub fn run_order(page: &QueuePage, now: DateTime<Utc>) -> Vec<&MergeEntry> {
    let state = QueueState {
        entries: page.entries.clone(),
        ..QueueState::default()
    };
    page.entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Queued && entry.parked_at.is_none())
        .filter(|entry| state.retry_at(&entry.branch).is_none_or(|at| now >= at))
        .collect()
}

/// Where a running entry is tested.
fn under_test(entry: &MergeEntry) -> &'static str {
    if entry.tested_by.is_some() {
        "being built and tested on the cloud runner"
    } else {
        "being built and tested here"
    }
}

/// Why a waiting entry can't start yet, other than its place in line.
fn held(
    page: &QueuePage,
    state: &QueueState,
    entry: &MergeEntry,
    target: &str,
    now: DateTime<Utc>,
) -> Option<String> {
    if entry.parked_at.is_some() {
        let target = if target.trim().is_empty() {
            "the target"
        } else {
            target
        };
        return Some(format!("waits for {target} to be fixed"));
    }
    if let Some(paused) = &page.paused {
        return Some(format!(
            "waits: the queue is held by {}: {}",
            paused.by, paused.reason
        ));
    }
    let hold = page
        .hold
        .as_ref()
        .filter(|hold| hold.kind != HoldKind::TargetBroken);
    if let Some(hold) = hold {
        return Some(format!("waits: {}", hold.reason));
    }
    state.throttle_note(&entry.branch, now)
}

/// A free entry's place in line, behind the free entries `ahead` and
/// the `running` ones.
fn in_line(ahead: &[&EntryId], running: &[&EntryId]) -> String {
    match (ahead, running) {
        ([], []) => "next in line".to_string(),
        ([], [one]) => format!("next, after {one} finishes testing"),
        ([], [first, rest @ ..]) => {
            format!("next, after {first} and {} more finish testing", rest.len())
        }
        ([first], _) => format!("waits behind {first}"),
        ([first, rest @ ..], _) => format!("waits behind {first} and {} more", rest.len()),
    }
}

#[cfg(test)]
mod tests;
