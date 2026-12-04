//! How long a run's steps usually take, and so how far along a run is
//! and when a waiting entry should start (`docs/merge-queue-runner.md`,
//! "Live feed and progress").
//!
//! - A step's usual time is the median of the times it took in the
//!   newest [`RECENT`] landed entries that recorded it: a median, so one
//!   cold build or one docs-only change doesn't move it much.
//! - A run under test still needs what its open step has left (never
//!   less than nothing) and the usual time of each step after it.
//! - A waiting entry starts once everything ahead of it ran: the runs
//!   under test finish, then each entry ahead in the line
//!   ([`crate::run_order`]) takes a usual run. No start is guessed while
//!   the queue holds, nor for an entry out of the line: parked, or of a
//!   branch waiting out its failures.
//! - Without a landed entry that recorded a step there is no estimate,
//!   and the tab shows the time elapsed alone.

use crate::entry::{EntryId, MergeEntry, MergeStatus};
use crate::live::{Stage, StageMark};
use crate::processor::QueuePage;
use crate::report::HoldKind;
use chrono::{DateTime, Duration, Utc};
use std::collections::HashMap;

/// Landed entries a step's usual time is made of.
pub const RECENT: usize = 10;

/// Each step's usual time, from the newest landed `entries` that
/// recorded it; a step none recorded has none.
#[must_use]
pub fn expected(entries: &[MergeEntry]) -> HashMap<Stage, Duration> {
    let mut landed: Vec<&MergeEntry> = entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Merged)
        .collect();
    landed.sort_by_key(|entry| std::cmp::Reverse(entry.finished_at));
    let mut took: HashMap<Stage, Vec<Duration>> = HashMap::new();
    for mark in landed.iter().flat_map(|entry| &entry.stages) {
        let Some(time) = mark.took().filter(|_| mark.passed == Some(true)) else {
            continue;
        };
        let times = took.entry(mark.stage).or_default();
        if times.len() < RECENT {
            times.push(time);
        }
    }
    took.into_iter()
        .filter_map(|(stage, times)| Some((stage, median(times)?)))
        .collect()
}

/// The middle of `times`, the lower of the two middles for an even count.
fn median(mut times: Vec<Duration>) -> Option<Duration> {
    times.sort();
    let middle = times.len().checked_sub(1)? / 2;
    times.get(middle).copied()
}

/// A whole run's usual time: every step's that has one; `None` when no
/// step has.
#[must_use]
pub fn usual_run(expected: &HashMap<Stage, Duration>) -> Option<Duration> {
    (!expected.is_empty()).then(|| expected.values().copied().sum())
}

/// What the run of `entry`, under test, still needs at `now`; `None`
/// without an estimate.
#[must_use]
pub fn remaining(
    entry: &MergeEntry,
    expected: &HashMap<Stage, Duration>,
    now: DateTime<Utc>,
) -> Option<Duration> {
    let Some(open) = entry.stages.iter().rev().find(|m| m.ended_at.is_none()) else {
        let ran = entry.started_at.map_or_else(Duration::zero, |at| now - at);
        return usual_run(expected).map(|usual| (usual - ran).max(Duration::zero()));
    };
    let left = expected
        .get(&open.stage)
        .map(|usual| (*usual - (now - open.started_at)).max(Duration::zero()))?;
    Some(left + after(open, expected))
}

/// The usual time of every step after `open`.
fn after(open: &StageMark, expected: &HashMap<Stage, Duration>) -> Duration {
    Stage::ALL
        .iter()
        .filter(|stage| **stage > open.stage)
        .filter_map(|stage| expected.get(stage))
        .copied()
        .sum()
}

/// When each entry in `page`'s line ([`crate::run_order`]) should start,
/// at `now`: none while the queue holds, or without an estimate.
#[must_use]
pub fn starts_at(
    page: &QueuePage,
    expected: &HashMap<Stage, Duration>,
    now: DateTime<Utc>,
) -> HashMap<EntryId, DateTime<Utc>> {
    let held = page.paused.is_some()
        || page
            .hold
            .as_ref()
            .is_some_and(|hold| hold.kind != HoldKind::TargetBroken);
    let Some(usual) = usual_run(expected).filter(|_| !held) else {
        return HashMap::new();
    };
    let running = page
        .entries
        .iter()
        .filter(|entry| entry.status == MergeStatus::Running)
        .filter_map(|entry| remaining(entry, expected, now))
        .max()
        .unwrap_or_else(Duration::zero);
    let mut at = now + running;
    let mut starts = HashMap::new();
    for entry in crate::waiting::run_order(page, now) {
        starts.insert(entry.id.clone(), at);
        at += usual;
    }
    starts
}

#[cfg(test)]
mod tests;
