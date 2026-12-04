//! Getting a repo's merge queue moving again when its cloud runner
//! stops landing, without waiting for the user: a runner can answer its
//! polls and land nothing, or not answer at all, for a whole night.
//!
//! # Invariants
//!
//! - A queue is stuck while work waits on the runner and no entry has
//!   started or finished a run for [`STUCK_AFTER`]: entries queued and
//!   none running while the runner answers; any queued or running while
//!   it doesn't. A queue held or paused waits on purpose and is never
//!   stuck. An entry that finished without running (cancelled, or
//!   replaced by a newer push while it waited) is no progress.
//! - A stuck queue's runner is started again once ([`Step::Restart`]):
//!   replaced on its node by a fresh one ([`RunnerHook::restart_in_place`]),
//!   since a start only reconnects to the runner its node runs, stuck or
//!   not; a node that can't restart it in place is started as before.
//!   Still stuck [`HAND_BACK_AFTER`] later, the queue is handed back to
//!   this computer ([`Step::HandBack`]) as the user's Stop would, so one
//!   landing owner at a time still holds.
//! - A runner that answers, with work queued or running and not paused,
//!   whose landing lease has looked dead ([`RemoteLease::looks_dead`]) for
//!   [`DEAD_FOR`], is stuck whatever its entries say: a runner that lands
//!   or waits renews it every poll. It is restarted in place; a restart
//!   that fails (a node from before the call) hands the queue back at the
//!   next look rather than starting it, which would only reconnect to the
//!   stuck runner; and a lease still dead [`DEAD_HAND_BACK_AFTER`] after
//!   the restart hands it back too. A runner that doesn't answer (asleep,
//!   waking) never falls under this rule. A lease that lives again starts
//!   the count over.
//! - The runner is tried again [`CLOUD_AGAIN_AFTER`] after a hand-back,
//!   once this computer lands nothing and holds no lease.
//! - Any start or finish of a run starts the count over.
//!
//! [`RemoteLease::looks_dead`]: aura_exec_merge_queue::lease::RemoteLease::looks_dead

use super::{lock, queue_busy, status, RunnerHook};
use aura_exec_merge_queue::runner::LinkState;
use aura_exec_merge_queue::{MergeEntry, MergeQueue, MergeStatus, QueuePage};
use chrono::{DateTime, Utc};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// How long work waits with nothing moving before the runner is
/// started again.
pub(super) const STUCK_AFTER: Duration = Duration::from_secs(5 * 60);
/// How long after that restart a queue still stuck is handed back.
pub(super) const HAND_BACK_AFTER: Duration = Duration::from_secs(10 * 60);
/// How long the landing lease may look dead, while work waits on a
/// runner that answers, before the runner is restarted.
pub(super) const DEAD_FOR: Duration = Duration::from_secs(3 * 60);
/// How long after that restart a lease still dead hands the queue back.
pub(super) const DEAD_HAND_BACK_AFTER: Duration = Duration::from_secs(5 * 60);
/// How long after a hand-back the runner is tried again.
pub(super) const CLOUD_AGAIN_AFTER: Duration = Duration::from_secs(60 * 60);

/// What one poll found of the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Look {
    /// Work waits on the runner
    pub(super) waiting: bool,
    /// The latest start or finish of any run
    pub(super) moved: Option<DateTime<Utc>>,
    /// Entries are queued or running, and the queue isn't paused
    pub(super) has_work: bool,
    /// The runner answers, and the landing lease looks dead
    pub(super) lease_dead: bool,
}

impl Look {
    /// What `page` of the hub's queue says, the runner answering its
    /// polls when `reachable`, the lease looking dead when `lease_dead`.
    pub(super) fn of(page: &QueuePage, reachable: bool, lease_dead: bool) -> Self {
        let held = page.held.is_some() || page.paused.is_some();
        let has = |status| page.entries.iter().any(|entry| entry.status == status);
        Self {
            waiting: !held && waiting(&page.entries, reachable),
            moved: page.entries.iter().filter_map(moved).max(),
            has_work: page.paused.is_none()
                && (has(MergeStatus::Queued) || has(MergeStatus::Running)),
            lease_dead: reachable && lease_dead,
        }
    }
}

fn waiting(entries: &[MergeEntry], reachable: bool) -> bool {
    let has = |status| entries.iter().any(|entry| entry.status == status);
    let queued = has(MergeStatus::Queued);
    let running = has(MergeStatus::Running);
    if reachable {
        queued && !running
    } else {
        queued || running
    }
}

/// When `entry`'s run last started or ended; `None` for one that never
/// ran, so a cancel or a newer push of a waiting entry is no progress.
fn moved(entry: &MergeEntry) -> Option<DateTime<Utc>> {
    let started = entry.started_at?;
    Some(
        entry
            .finished_at
            .map_or(started, |ended| ended.max(started)),
    )
}

/// What to do about the runner after a look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Step {
    Wait,
    /// Start the runner again
    Restart,
    /// Stop it and land on this computer
    HandBack,
}

/// How long the queue has been stuck, and what was done about it.
#[derive(Debug, Default)]
pub(super) struct Heal {
    since: Option<Instant>,
    moved: Option<DateTime<Utc>>,
    restarted: Option<Instant>,
    /// Since when the lease has looked dead while work waited
    dead_since: Option<Instant>,
    /// The restart made for a dead lease failed: hand back
    restart_failed: bool,
}

impl Heal {
    /// The step `look`, at `now`, calls for.
    pub(super) fn look(&mut self, look: Look, now: Instant) -> Step {
        if look.lease_dead && look.has_work {
            return self.lease_look(look, now);
        }
        if self.dead_since.is_some() || !look.waiting || look.moved != self.moved {
            // The lease lives again, or the queue moved or has nothing
            // waiting: whatever was done worked.
            *self = Self {
                since: look.waiting.then_some(now),
                moved: look.moved,
                ..Self::default()
            };
            return Step::Wait;
        }
        let since = *self.since.get_or_insert(now);
        match self.restarted {
            None if now.duration_since(since) >= STUCK_AFTER => {
                self.restarted = Some(now);
                Step::Restart
            }
            Some(at) if now.duration_since(at) >= HAND_BACK_AFTER => self.hand_back(look),
            _ => Step::Wait,
        }
    }

    /// The step `look`, at `now`, calls for while the lease looks dead
    /// and work waits: the entries' times count for nothing.
    fn lease_look(&mut self, look: Look, now: Instant) -> Step {
        let dead = *self.dead_since.get_or_insert(now);
        let restart_late = self
            .restarted
            .is_some_and(|at| now.duration_since(at) >= DEAD_HAND_BACK_AFTER);
        if self.restart_failed || restart_late {
            return self.hand_back(look);
        }
        if self.restarted.is_none() && now.duration_since(dead) >= DEAD_FOR {
            self.restarted = Some(now);
            return Step::Restart;
        }
        Step::Wait
    }

    fn hand_back(&mut self, look: Look) -> Step {
        *self = Self {
            moved: look.moved,
            ..Self::default()
        };
        Step::HandBack
    }

    /// The restart [`Self::look`] called for couldn't be made in place;
    /// whether to start the runner as before instead. Not for a dead
    /// lease: a start reconnects to the stuck runner, so the next look
    /// hands the queue back.
    pub(super) fn restart_failed(&mut self) -> bool {
        if self.dead_since.is_some() {
            self.restart_failed = true;
            return false;
        }
        true
    }

    /// How long the queue has been stuck, at `now`.
    pub(super) fn stuck_for(&self, now: Instant) -> Duration {
        let since = match (self.since, self.dead_since) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        since.map_or(Duration::ZERO, |since| now.duration_since(since))
    }
}

impl RunnerHook {
    /// What `heal` makes of the queue after a poll found `state`: none
    /// while this computer lands.
    pub(super) async fn heal_step(
        &self,
        heal: &mut Heal,
        state: Option<LinkState>,
        queue: &MergeQueue,
    ) -> Step {
        if matches!(state, Some(LinkState::Fallback | LinkState::Stopped)) {
            return Step::Wait;
        }
        let reachable = state == Some(LinkState::Runner);
        let page = queue.page(1).await;
        let look = Look::of(&page, reachable, self.lease.looks_dead());
        let now = Instant::now();
        let stuck = heal.stuck_for(now);
        let step = heal.look(look, now);
        let word = match step {
            Step::Wait => return step,
            Step::Restart => "starting the runner again",
            Step::HandBack => "handing the queue back to this computer",
        };
        warn!(
            stuck_s = stuck.as_secs(),
            lease_dead = look.lease_dead,
            "The merge queue lands nothing while merges wait; {word}"
        );
        lock(&self.status).healing(word, stuck);
        step
    }

    /// Make the restart a heal called for: replace the runner in place.
    /// Whether to start it as before instead ([`Heal::restart_failed`]).
    pub(super) async fn heal_restart(&self, heal: &mut Heal) -> bool {
        if self.restart_in_place().await {
            return false;
        }
        heal.restart_failed()
    }

    /// Have the linked runner replaced by a fresh one on its node; whether
    /// it was. `false` with no link, or when the node refused or couldn't
    /// be reached (logged).
    pub(super) async fn restart_in_place(&self) -> bool {
        let Some(link) = self.link.read().await.clone() else {
            return false;
        };
        match link.restart().await {
            Ok(()) => {
                info!("Replaced the merge queue's stuck runner on its machine");
                self.wake.notify_one();
                true
            }
            Err(error) => {
                warn!(%error, "Could not restart the merge queue runner in place; starting it again");
                false
            }
        }
    }

    /// Whether the runner the app stopped at `handed_back` is tried again
    /// now: [`CLOUD_AGAIN_AFTER`] on, with nothing waiting or running
    /// here and no lease held, so one owner lands at a time. Shows it
    /// starting when it is.
    pub(super) async fn may_return(&self, handed_back: Instant, queue: &MergeQueue) -> bool {
        if handed_back.elapsed() < CLOUD_AGAIN_AFTER
            || queue_busy(queue).await
            || self.lease.holds().await
        {
            return false;
        }
        info!("Trying the merge queue's cloud runner again after handing the queue back");
        self.gate.store(false, Ordering::SeqCst);
        self.show(status::Shown::resumed);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: Duration = Duration::from_secs(60);

    fn stuck(moved: Option<DateTime<Utc>>) -> Look {
        Look {
            waiting: true,
            moved,
            has_work: true,
            lease_dead: false,
        }
    }

    /// Work waits on a runner that answers, its lease dead.
    fn dead(moved: Option<DateTime<Utc>>) -> Look {
        Look {
            lease_dead: true,
            ..stuck(moved)
        }
    }

    #[test]
    fn a_stuck_queue_restarts_its_runner_then_is_handed_back() {
        let (mut heal, t0) = (Heal::default(), Instant::now());
        assert_eq!(heal.look(stuck(None), t0), Step::Wait);
        assert_eq!(heal.look(stuck(None), t0 + 4 * MIN), Step::Wait);
        assert_eq!(heal.look(stuck(None), t0 + 5 * MIN), Step::Restart);
        assert_eq!(heal.look(stuck(None), t0 + 14 * MIN), Step::Wait);
        assert_eq!(heal.look(stuck(None), t0 + 15 * MIN), Step::HandBack);
        assert_eq!(heal.look(stuck(None), t0 + 16 * MIN), Step::Wait);
    }

    #[test]
    fn any_start_or_finish_starts_the_count_over() {
        let (mut heal, t0) = (Heal::default(), Instant::now());
        heal.look(stuck(None), t0);
        let now = Utc::now();
        assert_eq!(heal.look(stuck(Some(now)), t0 + 6 * MIN), Step::Wait);
        assert_eq!(heal.look(stuck(Some(now)), t0 + 10 * MIN), Step::Wait);
        assert_eq!(heal.look(stuck(Some(now)), t0 + 11 * MIN), Step::Restart);
        let idle = Look {
            waiting: false,
            moved: Some(now),
            ..Look::default()
        };
        assert_eq!(heal.look(idle, t0 + 30 * MIN), Step::Wait);
        assert_eq!(heal.stuck_for(t0 + 31 * MIN), Duration::ZERO);
    }

    fn entry(status: MergeStatus) -> MergeEntry {
        let mut entry: MergeEntry = serde_json::from_value(serde_json::json!({
            "id": "q1", "branch": "b", "head": "h", "origin": {},
            "status": "queued", "enqueued_at": "2026-12-03T07:00:00Z",
        }))
        .unwrap();
        entry.status = status;
        entry
    }

    #[test]
    fn work_waits_on_a_runner_that_answers_only_while_nothing_runs() {
        let queued = [entry(MergeStatus::Queued)];
        let running = [entry(MergeStatus::Queued), entry(MergeStatus::Running)];
        assert!(waiting(&queued, true));
        assert!(!waiting(&running, true), "a run under way is the runner's");
        assert!(waiting(&running, false), "a mirror of one it can't reach");
        assert!(!waiting(&[entry(MergeStatus::Merged)], false));
    }

    #[test]
    fn a_dead_lease_restarts_the_runner_then_hands_the_queue_back() {
        let (mut heal, t0) = (Heal::default(), Instant::now());
        assert_eq!(heal.look(dead(None), t0), Step::Wait);
        assert_eq!(heal.look(dead(None), t0 + 2 * MIN), Step::Wait);
        assert_eq!(heal.look(dead(None), t0 + 3 * MIN), Step::Restart);
        assert_eq!(heal.look(dead(None), t0 + 7 * MIN), Step::Wait);
        assert_eq!(heal.look(dead(None), t0 + 8 * MIN), Step::HandBack);
    }

    #[test]
    fn a_failed_restart_for_a_dead_lease_hands_back_at_the_next_look() {
        let (mut heal, t0) = (Heal::default(), Instant::now());
        heal.look(dead(None), t0);
        assert_eq!(heal.look(dead(None), t0 + 3 * MIN), Step::Restart);
        assert!(
            !heal.restart_failed(),
            "no start: it reconnects to the stuck runner"
        );
        let next = t0 + 3 * MIN + Duration::from_secs(15);
        assert_eq!(heal.look(dead(None), next), Step::HandBack);
    }

    #[test]
    fn a_failed_restart_with_a_live_lease_starts_the_runner_as_before() {
        let (mut heal, t0) = (Heal::default(), Instant::now());
        heal.look(stuck(None), t0);
        assert_eq!(heal.look(stuck(None), t0 + 5 * MIN), Step::Restart);
        assert!(heal.restart_failed());
        assert_eq!(heal.look(stuck(None), t0 + 6 * MIN), Step::Wait);
    }

    #[test]
    fn while_the_lease_is_dead_entry_times_reset_nothing() {
        let (mut heal, t0) = (Heal::default(), Instant::now());
        heal.look(dead(None), t0);
        let later = Utc::now();
        assert_eq!(heal.look(dead(Some(later)), t0 + 2 * MIN), Step::Wait);
        assert_eq!(heal.look(dead(Some(later)), t0 + 3 * MIN), Step::Restart);
        // A run under way counts as work too: the lease says it is stuck.
        let running = Look {
            waiting: false,
            ..dead(Some(later))
        };
        assert_eq!(heal.look(running, t0 + 8 * MIN), Step::HandBack);
    }

    #[test]
    fn a_lease_that_lives_again_starts_the_count_over() {
        let (mut heal, t0) = (Heal::default(), Instant::now());
        heal.look(dead(None), t0);
        assert_eq!(heal.look(dead(None), t0 + 3 * MIN), Step::Restart);
        assert_eq!(heal.look(stuck(None), t0 + 4 * MIN), Step::Wait);
        assert_eq!(heal.look(dead(None), t0 + 5 * MIN), Step::Wait);
        assert_eq!(heal.look(dead(None), t0 + 8 * MIN), Step::Restart);
    }

    #[test]
    fn a_dead_lease_without_work_or_a_runner_that_answers_changes_nothing() {
        let mut page = QueuePage {
            entries: vec![entry(MergeStatus::Queued)],
            ..QueuePage::default()
        };
        assert!(!Look::of(&page, false, true).lease_dead, "asleep or waking");
        assert!(Look::of(&page, true, true).lease_dead);
        page.entries = vec![entry(MergeStatus::Merged)];
        let idle = Look::of(&page, true, true);
        assert!(!idle.has_work);
        let (mut heal, t0) = (Heal::default(), Instant::now());
        assert_eq!(heal.look(idle, t0), Step::Wait);
        assert_eq!(heal.look(idle, t0 + 30 * MIN), Step::Wait);
    }

    #[test]
    fn only_a_run_that_started_moves_the_queue() {
        let mut cancelled = entry(MergeStatus::Failed);
        cancelled.finished_at = Some(Utc::now());
        assert_eq!(moved(&cancelled), None, "it never ran");
        let mut merged = entry(MergeStatus::Merged);
        let started = Utc::now() - chrono::Duration::minutes(3);
        merged.started_at = Some(started);
        assert_eq!(moved(&merged), Some(started));
        merged.finished_at = Some(Utc::now());
        assert_eq!(moved(&merged), merged.finished_at);
    }
}
