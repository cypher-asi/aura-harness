//! Why a queue makes no progress, said where people look
//! (`docs/merge-queue-runner.md`, "Why nothing runs"): the QUEUE tab's
//! line under an entry next in line, `queue_status`, and a notice in the
//! channel's chat once nothing has started for a few minutes or a step
//! went quiet.
//!
//! The library's [`aura_exec_merge_queue::waits`] already says what the
//! processor that lands found the last time it looked for work. Only the
//! hub knows whether that processor is there at all: its cloud runner may
//! not answer, may not start, or may still be starting. A runner that
//! isn't alive explains an idle line before anything its last note says,
//! since that note is as old as the runner's last answer.
//!
//! ## Invariants
//!
//! - Only the entry next in line while nothing runs gets an explanation;
//!   every other entry waits behind it or behind a run, as it says.
//! - A notice names its entry and goes out once per entry and wait (an
//!   idle spell is keyed by when it began), or per entry, attempt and step
//!   for a quiet step ([`super::super::coordinator_view::notify::Notes`]).

use aura_exec_merge_queue::{ClaimNote, EntryId, MergeEntry, MergeStatus, QueuePage};
use aura_ui::events::MergeLiveView;
use chrono::{DateTime, Duration, TimeZone, Utc};
use serde_json::{json, Value};
use std::collections::HashMap;

/// How long an entry may be next in line with no run before the channel
/// is told: the runner's supervisor steps in at the same time.
pub(crate) const IDLE_NOTICE: Duration = Duration::minutes(5);
/// How long a run may say nothing before the channel is told.
pub(crate) const QUIET_NOTICE: i64 = 5 * 60;

/// What the line of an entry next in line starts with
/// ([`aura_exec_merge_queue::waits`]).
const NEXT: &str = "next in line";

/// A queue's cloud runner as the hub last found it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RunnerLiveness {
    /// Its machine, once started
    pub machine: Option<String>,
    /// Its state, as its HOST row says it
    pub state: &'static str,
    /// It answers the hub's polls (landing, idle or asleep)
    pub alive: bool,
    /// The hub lands, not the runner (stopped, or fallen back)
    pub hub_lands: bool,
    /// It hasn't answered yet: it starts
    pub starting: bool,
    /// When a poll last reached it, Unix seconds
    pub heard_at: Option<i64>,
    /// Why the last poll or start failed
    pub error: Option<String>,
    /// What the supervisor found wrong and does about it
    pub trouble: Option<String>,
}

impl RunnerLiveness {
    /// Why no runner can start a run, when none can: `None` while it
    /// answers, or while the hub lands itself.
    fn not_alive(&self) -> Option<String> {
        if self.alive || self.hub_lands {
            return None;
        }
        let machine = self.machine.as_deref().unwrap_or("its cloud runner");
        let why = self
            .error
            .as_deref()
            .map_or(String::new(), |error| format!(" ({error})"));
        if self.starting {
            return Some(format!(
                "no runner is alive yet: {machine} is starting{why}"
            ));
        }
        let heard = self
            .heard_at
            .and_then(|at| Utc.timestamp_opt(at, 0).single())
            .map_or_else(
                || "has never answered".to_string(),
                |at| format!("last answered at {}", at.format("%H:%M UTC")),
            );
        Some(format!(
            "no runner is alive: {machine} is {}, {heard}{why}",
            self.state
        ))
    }

    /// As `queue_status` shows it under `runner`.
    pub(crate) fn json(&self) -> Value {
        json!({
            "machine": self.machine,
            "state": self.state,
            "alive": self.alive,
            "hub_lands": self.hub_lands,
            "heard_at": self.heard_at.and_then(|at| Utc.timestamp_opt(at, 0).single()).map(|at| at.to_rfc3339()),
            "last_error": self.error,
            "trouble": self.trouble,
        })
    }
}

/// The processor's last look for work as `queue_status` shows it under
/// `processor`: what it found, why that keeps an entry waiting, when it
/// looked and since when it finds the same.
pub(crate) fn processor_json(note: Option<&ClaimNote>) -> Value {
    note.map_or(Value::Null, |note| {
        json!({
            "state": note.state.name(),
            "blocks": note.state.blocks(),
            "looked_at": note.at.to_rfc3339(),
            "since": note.since.to_rfc3339(),
        })
    })
}

/// Since when `entry` has been free to start in `page` with nothing
/// moving: its queueing, or the latest start or end of a run after it.
fn idle_since(page: &QueuePage, entry: &MergeEntry) -> DateTime<Utc> {
    let moved = page
        .entries
        .iter()
        .filter_map(|other| {
            let ended = other.finished_at.filter(|_| other.started_at.is_some());
            other.started_at.max(ended)
        })
        .max();
    moved.map_or(entry.enqueued_at, |moved| moved.max(entry.enqueued_at))
}

/// The entry next in line with nothing running, as `waits` says.
fn head<'a>(page: &'a QueuePage, waits: &HashMap<EntryId, String>) -> Option<&'a MergeEntry> {
    page.entries.iter().find(|entry| {
        entry.status == MergeStatus::Queued
            && waits
                .get(&entry.id)
                .is_some_and(|said| said.starts_with(NEXT))
    })
}

/// `waits` with the entry next in line saying why no runner starts it,
/// when the hub's `runner` says why: none is alive, or one answers and
/// has started nothing for [`IDLE_NOTICE`] without saying why.
pub(crate) fn explain_waits(
    waits: &mut HashMap<EntryId, String>,
    page: &QueuePage,
    runner: Option<&RunnerLiveness>,
    now: DateTime<Utc>,
) {
    let (Some(runner), Some(entry)) = (runner, head(page, waits)) else {
        return;
    };
    let id = entry.id.clone();
    let idle = now - idle_since(page, entry);
    let why = runner.not_alive().or_else(|| {
        let unexplained = waits.get(&id).is_some_and(|said| said == NEXT);
        (runner.alive && unexplained && idle >= IDLE_NOTICE).then(|| {
            let machine = runner.machine.as_deref().unwrap_or("the cloud runner");
            format!(
                "{machine} answers but has started nothing for {} min",
                idle.num_minutes()
            )
        })
    });
    if let Some(why) = why {
        waits.insert(id, format!("{NEXT}, but {why}"));
    }
}

/// A notice for the channel: its entry, what it is about (told once per
/// entry), and its line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stall {
    pub id: String,
    pub key: String,
    pub line: String,
}

/// What the channel should hear of `page` at `now`: the entry next in
/// line with no run for [`IDLE_NOTICE`], and each run quiet for
/// [`QUIET_NOTICE`], with what `waits` and its `live` view say why.
pub(crate) fn stalls(
    page: &QueuePage,
    waits: &HashMap<EntryId, String>,
    live: &[MergeLiveView],
    now: DateTime<Utc>,
) -> Vec<Stall> {
    let mut out = Vec::new();
    if let Some(entry) = head(page, waits) {
        let since = idle_since(page, entry);
        let idle = now - since;
        if idle >= IDLE_NOTICE {
            let said = waits.get(&entry.id).map_or(NEXT, String::as_str);
            let why = said
                .strip_prefix(NEXT)
                .and_then(|rest| rest.strip_prefix(", but "))
                .unwrap_or("nothing says why yet");
            out.push(Stall {
                id: entry.id.to_string(),
                key: format!("idle since {}", since.timestamp()),
                line: format!(
                    "{} has been next in line for {} min and no run started: {why}",
                    entry.id,
                    idle.num_minutes()
                ),
            });
        }
    }
    out.extend(
        page.entries
            .iter()
            .filter_map(|entry| quiet(entry, live, now)),
    );
    out
}

/// The notice of `entry`'s run gone quiet for [`QUIET_NOTICE`] at `now`,
/// as its `live` view tells: its step and what it does or waits on.
fn quiet(entry: &MergeEntry, live: &[MergeLiveView], now: DateTime<Utc>) -> Option<Stall> {
    if entry.status != MergeStatus::Running {
        return None;
    }
    let view = live.iter().find(|view| view.id == entry.id.as_str())?;
    let quiet = view.quiet_at(now.timestamp())?;
    if quiet.secs < QUIET_NOTICE {
        return None;
    }
    let step = view.open_stage().map_or_else(
        || "run".to_string(),
        |stage| format!("{} step", stage.stage),
    );
    Some(Stall {
        id: entry.id.to_string(),
        key: format!("quiet {} {step}", entry.attempts),
        line: format!(
            "{}'s {step} went quiet: {}",
            entry.id,
            quiet.said(view.pulse.as_ref())
        ),
    })
}

#[cfg(test)]
mod tests;
