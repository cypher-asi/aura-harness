//! Getting a repo's merge queue moving again when its cloud runner
//! stops landing, without waiting for the user: a runner can answer its
//! polls and land nothing, or not answer at all, for a whole night.
//!
//! # Invariants
//!
//! - A queue is stuck while work waits on the runner and nothing has
//!   started or finished for [`STUCK_AFTER`]: entries queued and none
//!   running while the runner answers; any queued or running while it
//!   doesn't. A queue held or paused waits on purpose and is never stuck.
//! - A stuck queue's runner is started again once ([`Step::Restart`]):
//!   replaced on its node by a fresh one ([`RunnerHook::restart_in_place`]).
//!   Still stuck [`HAND_BACK_AFTER`] later, the queue is handed back to
//!   this computer ([`Step::HandBack`]) as the user's Stop would, so one
//!   landing owner at a time still holds.
//! - A node that can't restart its runner in place (one from before
//!   `/v1/queue/restart` answers `404`) has the queue handed back at once
//!   ([`RunnerHook::restart`]): a start only reconnects to the runner its
//!   node still runs, stuck or not, and the hand-back's Stop is what
//!   frees a stuck one (q844 on 2026-12-04).
//! - The runner is tried again [`CLOUD_AGAIN_AFTER`] after a hand-back,
//!   once this computer lands nothing and holds no lease.
//! - Any start or finish starts the count over.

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
/// How long after a hand-back the runner is tried again.
pub(super) const CLOUD_AGAIN_AFTER: Duration = Duration::from_secs(60 * 60);

/// What one poll found of the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Look {
    /// Work waits on the runner
    pub(super) waiting: bool,
    /// The latest start or finish of any entry
    pub(super) moved: Option<DateTime<Utc>>,
}

impl Look {
    /// What `page` of the hub's queue says, the runner answering its
    /// polls when `reachable`.
    pub(super) fn of(page: &QueuePage, reachable: bool) -> Self {
        let held = page.held.is_some() || page.paused.is_some();
        Self {
            waiting: !held && waiting(&page.entries, reachable),
            moved: page.entries.iter().filter_map(moved).max(),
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

fn moved(entry: &MergeEntry) -> Option<DateTime<Utc>> {
    entry.started_at.max(entry.finished_at)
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
}

impl Heal {
    /// The step `look`, at `now`, calls for.
    pub(super) fn look(&mut self, look: Look, now: Instant) -> Step {
        if !look.waiting || look.moved != self.moved {
            *self = Self {
                since: look.waiting.then_some(now),
                moved: look.moved,
                restarted: None,
            };
            return Step::Wait;
        }
        let since = *self.since.get_or_insert(now);
        match self.restarted {
            None if now.duration_since(since) >= STUCK_AFTER => {
                self.restarted = Some(now);
                Step::Restart
            }
            Some(at) if now.duration_since(at) >= HAND_BACK_AFTER => {
                self.handed_back();
                Step::HandBack
            }
            _ => Step::Wait,
        }
    }

    /// How long the queue has been stuck, at `now`.
    pub(super) fn stuck_for(&self, now: Instant) -> Duration {
        self.since
            .map_or(Duration::ZERO, |since| now.duration_since(since))
    }

    /// The queue was handed back: the count starts over.
    fn handed_back(&mut self) {
        *self = Self {
            moved: self.moved,
            ..Self::default()
        };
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
        let look = Look::of(&queue.page(1).await, state == Some(LinkState::Runner));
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
            "The merge queue lands nothing while merges wait; {word}"
        );
        lock(&self.status).healing(word, stuck);
        step
    }

    /// A heal's [`Step::Restart`] of the runner that answers its polls:
    /// [`Step::Wait`] once it is replaced on its node, else
    /// [`Step::HandBack`] at once, with `heal` started over.
    pub(super) async fn restart(&self, heal: &mut Heal) -> Step {
        if self.restart_in_place().await {
            return Step::Wait;
        }
        warn!("The merge queue's runner can't be replaced on its machine; handing the queue back to this computer");
        lock(&self.status).healing(
            "handing the queue back to this computer",
            heal.stuck_for(Instant::now()),
        );
        heal.handed_back();
        Step::HandBack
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
                warn!(%error, "Could not restart the merge queue runner in place");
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
}
