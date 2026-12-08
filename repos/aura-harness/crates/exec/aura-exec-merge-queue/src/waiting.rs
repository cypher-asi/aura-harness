//! What each open entry of a queue waits for, in one plain sentence: the
//! line the QUEUE tab shows under an entry's state, and the coordinator's
//! `queue_status` reads as `waiting_for`.
//!
//! The first that fits says it: under test (on the cloud runner or
//! here), parked behind a broken target, held by hand, held by the
//! queue, its branch waiting out its failures, or its place in line.
//!
//! An entry next in line while nothing runs says why it doesn't start
//! when the processor's last look for work says ([`not_started`]): the
//! lease held elsewhere, a refused login, a drain, a failed step, a loop
//! that stopped looking, or a look that found nothing to start after the
//! entry was queued. Only a fresh look that is about to start it leaves
//! `next in line` alone.
//!
//! The line is [`run_order`]: the one order the queue runs its waiting
//! entries in. What each entry waits behind, IN FLIGHT's places and the
//! estimates of when each starts all read it, so they agree with each
//! other and with what the queue claims next.

use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::processor::{ClaimNote, ClaimState, QueuePage};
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
                let said = in_line(&line[..place], &running);
                if place > 0 || !running.is_empty() {
                    return Some(said);
                }
                Some(match not_started(page.claims.as_ref(), entry, now) {
                    Some(why) => format!("{said}, but {why}"),
                    None => said,
                })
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

/// How long the processor's loop may go without looking for work before
/// it reads as stopped: it looks every 15 s while it waits, so this is a
/// dozen looks missed.
const STALE_LOOK: chrono::Duration = chrono::Duration::minutes(3);
/// How long after an entry was queued a look that found nothing to start
/// should have found it: the hub's mirror and the clocks of two machines
/// differ by this much at most.
const FOUND_AFTER: chrono::Duration = chrono::Duration::minutes(1);

/// Why `entry`, next in line with nothing running, doesn't start, as the
/// processor's last look for work (`note`) says at `now`; `None` when it
/// doesn't say or is about to start it.
fn not_started(note: Option<&ClaimNote>, entry: &MergeEntry, now: DateTime<Utc>) -> Option<String> {
    let note = note?;
    let minutes = |since: DateTime<Utc>| (now - since).num_minutes().max(0);
    let hhmm = |at: DateTime<Utc>| at.format("%H:%M UTC").to_string();
    if now - note.at >= STALE_LOOK {
        return Some(match (&note.state, note.state.blocks()) {
            (ClaimState::Stepping, _) => format!(
                "the queue's processor started a step {} min ago and hasn't started it",
                minutes(note.at)
            ),
            (_, Some(why)) => format!(
                "the queue's processor last looked for work {} min ago ({why})",
                minutes(note.at)
            ),
            (_, None) => format!(
                "the queue's processor last looked for work {} min ago",
                minutes(note.at)
            ),
        });
    }
    if let Some(why) = note.state.blocks() {
        return Some(format!("{why} (since {})", hhmm(note.since)));
    }
    let looked_after_queued = note.at >= entry.enqueued_at + FOUND_AFTER;
    (note.state == ClaimState::NothingToStart && looked_after_queued).then(|| {
        format!(
            "the queue's processor found nothing to start at {}: it may not have this entry",
            hhmm(note.at)
        )
    })
}

#[cfg(test)]
mod claim_tests;
#[cfg(test)]
mod tests;
