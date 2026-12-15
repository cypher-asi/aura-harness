//! Pre-ship checks on the runner (`docs/merge-queue-runner.md` §7,
//! "Pre-ship check"): `git_ship` pushes the commit it is about to ship
//! (the agent's branch merged with the target) to a scratch ref, and the
//! runner checks it with the target's `preship` command in a worktree and
//! build cache of its own, warm from the last one. The agent's machine
//! builds nothing; it runs the check itself only when no runner can.
//!
//! ## Invariants
//!
//! - The command is read from the target's commit the ship merged
//!   ([`PreshipRequest::base`]), never from the commit checked: a branch
//!   can't change what it is checked with.
//! - Only the check's own failure fails a job. A commit that can't be
//!   fetched, a moved scratch ref, a check that couldn't start or ran past
//!   [`PRESHIP_LIMIT`] (its wait for a slot included) is
//!   [`PreshipState::Unfinished`], and the ship goes on as when the check
//!   times out on the agent's machine.
//! - Scratch refs live under [`PRESHIP_REFS`], outside `refs/heads`, so
//!   no intake queues them and no PR opens for them.
//! - Jobs are memory only: a node that restarted has none, and the asker
//!   sends its job again ([`super::RunnerLink::preship`]).

mod prune;
mod run;

use super::QueueRunner;
use crate::checks::PassedChecks;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub(super) use prune::ScratchRefs;
pub use prune::SCRATCH_TTL;

/// Longest a pre-ship check may take on the runner, its wait for a slot
/// included: what `git_ship` gives one on the agent's machine.
pub const PRESHIP_LIMIT: Duration = Duration::from_secs(30 * 60);
/// Pre-ship checks the runner runs at once, beside the queue's own.
pub const PRESHIP_SLOTS: usize = 1;
/// Where a ship pushes the commit it wants checked.
pub const PRESHIP_REFS: &str = "refs/aura-preship/";
/// How long a finished job is kept for its asker to read.
const KEEP_FINISHED: Duration = Duration::from_secs(60 * 60);

/// A commit to check before it ships: `POST /v1/queue/preship`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreshipRequest {
    /// The branch being shipped, for the log
    pub branch: String,
    /// The commit to check: the branch merged with the target
    pub head: String,
    /// The target's commit the branch was merged with; the command is
    /// read from it, and the check covers what changed since it
    pub base: String,
    /// The ref on the remote holding `head`, under [`PRESHIP_REFS`]
    pub reference: String,
    /// The most time the asker can wait, in seconds: the job gets no
    /// longer, nor more than the runner's own limit
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_secs: Option<u64>,
}

impl PreshipRequest {
    /// The scratch ref a ship of `branch` pushes its commit to.
    #[must_use]
    pub fn scratch_ref(branch: &str) -> String {
        format!("{PRESHIP_REFS}{branch}")
    }
}

/// A pre-ship job as the runner reports it: `GET /v1/queue/preship/{id}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreshipJob {
    /// The runner's name for it
    pub id: String,
    /// Where it is
    #[serde(flatten)]
    pub state: PreshipState,
}

/// Where a pre-ship job is, and how it ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum PreshipState {
    /// Waiting for a free slot
    Waiting,
    /// Being checked
    Running,
    /// The check passed
    Passed {
        /// The command that ran
        command: String,
        /// How long it took, in seconds
        secs: u64,
    },
    /// The check ran and failed: the ship stops
    Failed {
        /// The command that ran
        command: String,
        /// How it ended, with the end of its output
        output: String,
        /// How long it took, in seconds
        secs: u64,
    },
    /// No verdict: the commit couldn't be had, or the check couldn't
    /// start or finish in time. The ship goes on; the queue checks it
    Unfinished {
        /// Why
        reason: String,
    },
    /// The target names no pre-ship check
    NoCheck,
}

impl PreshipState {
    /// Whether the job has ended.
    #[must_use]
    pub const fn is_done(&self) -> bool {
        !matches!(self, Self::Waiting | Self::Running)
    }
}

/// The runner's pre-ship jobs and the slots they run in.
#[derive(Debug)]
pub(super) struct PreshipJobs {
    jobs: Mutex<HashMap<String, Kept>>,
    slots: Arc<tokio::sync::Semaphore>,
    /// The slot numbers no job holds
    free: Mutex<Vec<usize>>,
    next: AtomicU64,
    limit: Duration,
    /// Where a passing check is kept for the queue's run of the same code
    passed: Arc<PassedChecks>,
    /// Where the checks run confined, on a cloud runner
    jail: Option<crate::checks::CheckJail>,
}

#[derive(Debug)]
struct Kept {
    state: PreshipState,
    ended: Option<Instant>,
}

impl PreshipJobs {
    /// `slots` jobs at a time, each given `limit`, keeping their passes
    /// in `passed`.
    pub(super) fn new(slots: usize, limit: Duration, passed: Arc<PassedChecks>) -> Self {
        let slots = slots.max(1);
        Self {
            jobs: Mutex::new(HashMap::new()),
            slots: Arc::new(tokio::sync::Semaphore::new(slots)),
            free: Mutex::new((1..=slots).rev().collect()),
            next: AtomicU64::new(1),
            limit,
            passed,
            jail: None,
        }
    }

    /// These jobs, checking in `jail` when there is one.
    pub(super) fn with_jail(mut self, jail: Option<crate::checks::CheckJail>) -> Self {
        self.jail = jail;
        self
    }

    fn jobs(&self) -> std::sync::MutexGuard<'_, HashMap<String, Kept>> {
        self.jobs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// A new job, waiting; jobs finished more than [`KEEP_FINISHED`] ago
    /// are forgotten.
    fn open(&self) -> String {
        let id = format!("p{}", self.next.fetch_add(1, Ordering::SeqCst));
        let mut jobs = self.jobs();
        jobs.retain(|_, kept| kept.ended.is_none_or(|at| at.elapsed() < KEEP_FINISHED));
        jobs.insert(
            id.clone(),
            Kept {
                state: PreshipState::Waiting,
                ended: None,
            },
        );
        id
    }

    fn set(&self, id: &str, state: PreshipState) {
        if let Some(kept) = self.jobs().get_mut(id) {
            if state.is_done() {
                kept.ended = Some(Instant::now());
            }
            kept.state = state;
        }
    }

    fn get(&self, id: &str) -> Option<PreshipJob> {
        self.jobs().get(id).map(|kept| PreshipJob {
            id: id.to_string(),
            state: kept.state.clone(),
        })
    }

    fn take_slot(&self) -> usize {
        self.free
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .pop()
            .unwrap_or(1)
    }

    fn give_slot(&self, k: usize) {
        self.free
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .push(k);
    }
}

impl QueueRunner {
    /// This runner, running `slots` pre-ship checks at once, each given
    /// `limit` (its wait for a slot included).
    #[must_use]
    pub fn with_preship(mut self, slots: usize, limit: Duration) -> Self {
        let passed = Arc::clone(&self.preship.passed);
        self.preship = Arc::new(PreshipJobs::new(slots, limit, passed));
        self
    }

    /// Start checking `request`'s commit; the job, waiting. It runs until
    /// it ends or the runner stops.
    pub fn preship_start(&self, request: PreshipRequest) -> PreshipJob {
        let jobs = Arc::clone(&self.preship);
        let id = jobs.open();
        let work = run::Work {
            repo: self.queue.repo().clone(),
            remote: self.spec.remote.clone(),
            passed: Arc::clone(&self.preship.passed),
            jail: self.preship.jail.clone(),
        };
        let cancel = self.cancel.clone();
        let job = id.clone();
        let limit = request.limit_secs.map_or(self.preship.limit, |secs| {
            self.preship.limit.min(Duration::from_secs(secs))
        });
        tokio::spawn(async move {
            let deadline = tokio::time::Instant::now() + limit;
            let ran = async {
                let Ok(_permit) = Arc::clone(&jobs.slots).acquire_owned().await else {
                    return PreshipState::Unfinished {
                        reason: "the runner is stopping".to_string(),
                    };
                };
                let Some(left) = deadline.checked_duration_since(tokio::time::Instant::now())
                else {
                    return PreshipState::Unfinished {
                        reason: "no slot was free in time".to_string(),
                    };
                };
                jobs.set(&job, PreshipState::Running);
                let k = jobs.take_slot();
                let state = work.check(&request, &job, k, left).await;
                jobs.give_slot(k);
                state
            };
            let state = tokio::select! {
                state = ran => state,
                () = cancel.cancelled() => PreshipState::Unfinished {
                    reason: "the runner stopped while it checked".to_string(),
                },
            };
            tracing::info!(id = %job, branch = %request.branch, ?state, "Pre-ship check ended");
            jobs.set(&job, state);
        });
        PreshipJob {
            id,
            state: PreshipState::Waiting,
        }
    }

    /// The pre-ship job `id`; `None` when this runner has none of that
    /// name (it restarted since, or it ended long ago).
    #[must_use]
    pub fn preship_job(&self, id: &str) -> Option<PreshipJob> {
        self.preship.get(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_reads_flat_with_its_state() {
        let job = PreshipJob {
            id: "p1".to_string(),
            state: PreshipState::Failed {
                command: "make test".to_string(),
                output: "boom".to_string(),
                secs: 3,
            },
        };
        let json = serde_json::to_value(&job).unwrap_or_default();
        assert_eq!(json["id"], "p1");
        assert_eq!(json["state"], "failed");
        assert_eq!(json["output"], "boom");
        let back: PreshipJob = serde_json::from_value(json).unwrap_or(PreshipJob {
            id: String::new(),
            state: PreshipState::NoCheck,
        });
        assert_eq!(back, job);
    }

    #[test]
    fn only_waiting_and_running_jobs_are_not_done() {
        assert!(!PreshipState::Waiting.is_done());
        assert!(!PreshipState::Running.is_done());
        assert!(PreshipState::NoCheck.is_done());
        assert!(PreshipState::Unfinished {
            reason: String::new()
        }
        .is_done());
    }

    #[test]
    fn a_scratch_ref_is_outside_the_branches() {
        let reference = PreshipRequest::scratch_ref("aura/fix-rus1");
        assert_eq!(reference, "refs/aura-preship/aura/fix-rus1");
        assert!(!reference.starts_with("refs/heads/"));
    }

    #[test]
    fn slots_are_handed_out_and_back() {
        let jobs = PreshipJobs::new(2, PRESHIP_LIMIT, Arc::default());
        let (a, b) = (jobs.take_slot(), jobs.take_slot());
        assert_eq!((a, b), (1, 2));
        jobs.give_slot(a);
        assert_eq!(jobs.take_slot(), 1);
    }
}
