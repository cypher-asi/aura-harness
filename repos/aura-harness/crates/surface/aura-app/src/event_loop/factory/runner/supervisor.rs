//! Keeping a repo's merge queue landing while its cloud runner is on,
//! whatever goes wrong on the runner, without waiting for the user.
//!
//! The runner can fail in more ways than anyone lists (a node that
//! answers while its processor hangs, one that never answers, a build
//! without the calls the hub would heal it with), so nothing here asks
//! it how it is. Each poll gathers [`Facts`] that don't depend on it
//! (the lease on GitHub, the hub's own copy of the queue, whether its
//! node answered) and [`decide`] climbs one [`Ladder`]: recycle the
//! runner's machine, again, then replace it with a fresh one. The queue
//! never comes back to this computer on its own (`docs/aura-in-the-cloud.md`
//! P8): merges wait for the runner, and only the user's own choice lands
//! them here.
//!
//! # Invariants
//!
//! - The runner is in trouble only while work waits on it and the queue
//!   doesn't hold on purpose ([`trouble`]): its lease ran out (only a
//!   runner whose processor stopped lets it run out), its node hasn't
//!   answered for [`SILENT_AFTER`] (unless its lease is live: a runner
//!   that renews it works, and the hub links it again), it started
//!   nothing for [`IDLE_AFTER`] while entries waited, or its run hasn't
//!   moved for [`RUN_AFTER`].
//! - Trouble recycles the runner ([`Action::Recycle`]) at most
//!   [`RECYCLES`] times, each given [`RECYCLE_WAIT`] to get going; then
//!   its machine is replaced with a fresh one ([`Action::Replace`]), at
//!   most once every [`REPLACE_EVERY`]. A replacement destroys a disk, so
//!   it needs proof the runner stopped: the lease, read from GitHub, ran
//!   out or is gone ([`may_replace`]). Silence alone, which a laptop that
//!   lost its network also sees, never replaces a runner. Without that
//!   proof the ladder starts over once [`REPLACE_EVERY`] passed since the
//!   last recycle, and merges wait meanwhile.
//! - Any start or end of a run starts the ladder over. Entries finished
//!   without running (cancelled, superseded) aren't the runner's doing
//!   and don't.
//! - Every time is a wall-clock time from the queue file, the lease or
//!   the ladder, and the ladder is saved with the queue (`ladder.rs`): a
//!   restart of the app goes on up the ladder where it was, rather than
//!   starting a new count it may never finish.
//! - A runner on another build than the hub's is recycled onto it
//!   ([`Action::Upgrade`]) only while no run is under way there: an
//!   idle one at once, a busy one once it says it is drained
//!   ([`Action::Drain`]: it finished its run and starts no other). Each
//!   hub build is tried once; one the runner still isn't on after that
//!   is tried again every [`UPGRADE_EVERY`]. One that can't be drained
//!   keeps landing on its own build. Its queue is mirrored once more
//!   before it is recycled (`update.rs`); an upgrade that mirror puts off
//!   isn't counted as tried.
//! - A runner on a new build is on probation until it lands
//!   ([`probation`]); a build that fails it is rolled back
//!   ([`Action::RollBack`]) before anything else the ladder would do,
//!   and isn't offered to the runner again until the hub's build changes.

use super::probation::{self, Probation, Rejected};
use aura_exec_merge_queue::lease::LeaseSeen;
use aura_exec_merge_queue::{MergeEntry, MergeStatus, RunRecord};
use chrono::{DateTime, Duration, Utc};
use serde::{Deserialize, Serialize};

/// How long the runner's node may not answer while work waits.
pub(super) const SILENT_AFTER: Duration = Duration::minutes(3);
/// How long entries may wait with nothing running on a runner that
/// answers.
pub(super) const IDLE_AFTER: Duration = Duration::minutes(5);
/// How long a run may go without moving: past the runner's own limit
/// on one entry (3 hours), with a margin.
pub(super) const RUN_AFTER: Duration = Duration::minutes(3 * 60 + 15);
/// Recycles before the runner's machine is replaced.
pub(super) const RECYCLES: u32 = 2;
/// How long a recycled or replaced runner has to get going.
pub(super) const RECYCLE_WAIT: Duration = Duration::minutes(5);
/// The least time between two replacements of the runner's machine, and
/// how long a ladder that can't replace it waits before it starts over.
pub(super) const REPLACE_EVERY: Duration = Duration::hours(1);
/// How often a runner is recycled onto a hub build it was recycled onto
/// already and still doesn't run.
pub(super) const UPGRADE_EVERY: Duration = Duration::hours(6);

/// The runner's node, as the last poll found it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Reach {
    /// It answered
    Answers,
    /// It didn't, or no runner is linked yet
    Silent,
}

/// What one poll found, none of it from the runner's word but `reach`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Facts {
    pub(super) now: DateTime<Utc>,
    pub(super) queued: bool,
    pub(super) running: bool,
    /// The latest start or end of a run
    pub(super) moved: Option<DateTime<Utc>>,
    /// Since when entries wait with nothing moving
    pub(super) waiting_since: Option<DateTime<Utc>>,
    /// The queue holds on purpose: by hand, or for a broken target
    pub(super) held: bool,
    pub(super) reach: Reach,
    /// The lease on GitHub, when it was read
    pub(super) lease: Option<LeaseSeen>,
    /// The hub's cloud build, when the runner's node runs another
    pub(super) outdated: Option<String>,
    /// The runner said it is drained: no run is under way there
    pub(super) drained: bool,
    /// The runner refused a drain: a build from before the call
    pub(super) drain_refused: bool,
    /// The build the runner's node runs, as its link found it
    pub(super) node: Option<String>,
    /// The newest runs, the runner's mirrored in, while it is on
    /// probation
    pub(super) runs: Vec<RunRecord>,
}

impl Facts {
    /// The facts of the hub's queue `entries` at `now`; the rest as
    /// found.
    pub(super) fn of(entries: &[MergeEntry], now: DateTime<Utc>) -> Self {
        let has = |status| entries.iter().any(|entry| entry.status == status);
        let moved = entries.iter().filter_map(moved).max();
        let oldest = entries
            .iter()
            .filter(|entry| entry.status == MergeStatus::Queued)
            .map(|entry| entry.enqueued_at)
            .min();
        Self {
            now,
            queued: has(MergeStatus::Queued),
            running: has(MergeStatus::Running),
            moved,
            waiting_since: oldest.map(|oldest| moved.map_or(oldest, |moved| moved.max(oldest))),
            held: false,
            reach: Reach::Silent,
            lease: None,
            outdated: None,
            drained: false,
            drain_refused: false,
            node: None,
            runs: Vec::new(),
        }
    }
}

/// When `entry` last moved: it started, or it ended after running.
fn moved(entry: &MergeEntry) -> Option<DateTime<Utc>> {
    let ended = entry.finished_at.filter(|_| entry.started_at.is_some());
    entry.started_at.max(ended)
}

/// How far up the ladder the queue is, saved with the queue.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Ladder {
    /// The latest move it saw: another starts the ladder over
    #[serde(default)]
    pub(super) moved: Option<DateTime<Utc>>,
    /// Since when the runner hasn't answered
    #[serde(default)]
    pub(super) silent_since: Option<DateTime<Utc>>,
    /// Recycles since the last move
    #[serde(default)]
    pub(super) recycles: u32,
    #[serde(default)]
    pub(super) recycled_at: Option<DateTime<Utc>>,
    /// When its machine was last replaced with a fresh one. A ladder saved
    /// by a build from before P8 may also have `handed_back_at` and
    /// `handed_back_why`, which are ignored: the queue goes back to the
    /// runner.
    #[serde(default)]
    pub(super) replaced_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub(super) upgraded_at: Option<DateTime<Utc>>,
    /// The hub build it was recycled onto then
    #[serde(default)]
    pub(super) upgraded_to: Option<String>,
    /// The build its node was last found on
    #[serde(default)]
    pub(super) node: Option<String>,
    /// Its new build's probation, while it is on one
    #[serde(default)]
    pub(super) probation: Option<Probation>,
    /// The build it rejected, until the hub's build is another
    #[serde(default)]
    pub(super) rejected: Option<Rejected>,
}

/// What to do about the runner after a poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Action {
    Wait,
    /// Put its machine to sleep and start it again; the `attempt`th
    /// time, because of `why`
    Recycle {
        why: String,
        attempt: u32,
    },
    /// Destroy its machine and start it on a fresh one, because of `why`
    Replace {
        why: String,
    },
    /// Recycle an idle or drained runner onto the hub's build
    Upgrade,
    /// Ask a busy runner on another build to drain, so it can be
    /// upgraded between entries
    Drain,
    /// Put the runner's `previous` build back in place of `build`, which
    /// failed its probation because of `why`
    RollBack {
        build: String,
        previous: Option<String>,
        why: String,
    },
}

/// The step `facts` call for, `ladder` climbed by it.
pub(super) fn decide(facts: &Facts, ladder: &mut Ladder) -> Action {
    let now = facts.now;
    match facts.reach {
        Reach::Silent => {
            ladder.silent_since.get_or_insert(now);
        }
        Reach::Answers => ladder.silent_since = None,
    }
    if facts.moved != ladder.moved {
        ladder.moved = facts.moved;
        ladder.recycles = 0;
        ladder.recycled_at = None;
    }
    if let Some(roll_back) = probation::review(facts, ladder) {
        return roll_back;
    }
    let Some(why) = trouble(facts, ladder) else {
        return upgrade(facts, ladder);
    };
    if ladder.recycled_at.is_some_and(|at| now - at < RECYCLE_WAIT) {
        return Action::Wait;
    }
    let start_over = ladder
        .recycled_at
        .is_some_and(|at| now - at >= REPLACE_EVERY);
    if ladder.recycles >= RECYCLES && may_replace(facts, ladder) {
        ladder.recycles = 0;
        ladder.recycled_at = Some(now);
        ladder.replaced_at = Some(now);
        return Action::Replace { why };
    }
    if ladder.recycles >= RECYCLES && start_over {
        ladder.recycles = 0;
    }
    if ladder.recycles < RECYCLES {
        ladder.recycles += 1;
        ladder.recycled_at = Some(now);
        return Action::Recycle {
            why,
            attempt: ladder.recycles,
        };
    }
    Action::Wait
}

/// Whether the runner's machine may be replaced now: the lease read from
/// GitHub proves no runner lands (it ran out or is gone; one that can't
/// be read proves nothing), and the last replacement is at least
/// [`REPLACE_EVERY`] old.
pub(super) fn may_replace(facts: &Facts, ladder: &Ladder) -> bool {
    let stopped = matches!(
        facts.lease,
        Some(LeaseSeen::None | LeaseSeen::Expired { .. })
    );
    stopped
        && ladder
            .replaced_at
            .is_none_or(|at| facts.now - at >= REPLACE_EVERY)
}

/// Whether the ladder is at its top for `facts`: the runner is in
/// trouble, recycled [`RECYCLES`] times, and can't be replaced yet, so
/// merges wait for it.
pub(super) fn exhausted(facts: &Facts, ladder: &Ladder) -> bool {
    ladder.recycles >= RECYCLES && !may_replace(facts, ladder) && trouble(facts, ladder).is_some()
}

/// Why the runner fails the work waiting on it, if it does.
pub(super) fn trouble(facts: &Facts, ladder: &Ladder) -> Option<String> {
    if facts.held || !(facts.queued || facts.running) {
        return None;
    }
    let now = facts.now;
    if let Some(LeaseSeen::Expired { owner, at }) = &facts.lease {
        if owner.starts_with(RUNNER_OWNER) {
            return Some(format!(
                "its lease ran out at {} UTC, so it stopped working",
                at.format("%H:%M")
            ));
        }
    }
    let minutes = |since: DateTime<Utc>| (now - since).num_minutes();
    let silent = ladder
        .silent_since
        .filter(|&at| now - at >= SILENT_AFTER && !runner_renews(facts.lease.as_ref()));
    if let Some(since) = silent {
        return Some(format!("it hasn't answered for {} min", minutes(since)));
    }
    let waited = facts.waiting_since.filter(|&at| now - at >= IDLE_AFTER);
    if let (Reach::Answers, true, false, Some(since)) =
        (facts.reach, facts.queued, facts.running, waited)
    {
        return Some(format!(
            "it started nothing for {} min while merges waited",
            minutes(since)
        ));
    }
    let stalled = facts.moved.filter(|&at| now - at >= RUN_AFTER);
    if let (true, Some(since)) = (facts.running, stalled) {
        return Some(format!("its run hasn't moved for {} min", minutes(since)));
    }
    None
}

/// Whether `lease` is a cloud runner's, live: the runner renews it, so it
/// works, whether or not the hub can reach or link it. The hub then links
/// it again rather than recycle it.
fn runner_renews(lease: Option<&LeaseSeen>) -> bool {
    matches!(lease, Some(LeaseSeen::Live { owner, .. }) if owner.starts_with(RUNNER_OWNER))
}

/// How a cloud runner names itself as the lease's owner.
const RUNNER_OWNER: &str = "runner:";

/// For a runner that answers on another build than the hub's, unless it
/// was upgraded to that build within [`UPGRADE_EVERY`] or rejected it:
/// [`Action::Upgrade`] when it is idle or drained, [`Action::Drain`]
/// while it is busy and may be drained; else [`Action::Wait`].
fn upgrade(facts: &Facts, ladder: &mut Ladder) -> Action {
    let Some(build) = facts.outdated.as_deref() else {
        return Action::Wait;
    };
    let idle = !facts.queued && !facts.running;
    let tried = ladder.upgraded_to.as_deref() == Some(build)
        && ladder
            .upgraded_at
            .is_some_and(|at| facts.now - at < UPGRADE_EVERY);
    let rejected = ladder
        .rejected
        .as_ref()
        .is_some_and(|rejected| rejected.build == build);
    if facts.reach != Reach::Answers || tried || rejected {
        return Action::Wait;
    }
    if idle || facts.drained {
        ladder.upgraded_at = Some(facts.now);
        ladder.upgraded_to = Some(build.to_string());
        return Action::Upgrade;
    }
    if facts.drain_refused {
        return Action::Wait;
    }
    Action::Drain
}

#[cfg(test)]
mod tests;
