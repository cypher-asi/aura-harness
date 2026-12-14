//! Starting a [`QueueRunner`]: its repo, work folder, cache, lease and
//! queue opened, and its processor going, all within a time limit
//! ([`START_LIMIT`]).

use super::{QueueRunner, RunnerSpec, START_LIMIT};
use crate::checks::{CheckJail, PassedChecks};
use crate::config::QueueConfig;
use crate::error::QueueError;
use crate::follow::TargetFollower;
use crate::forge::Forge;
use crate::integrate::{GitIntegrator, RepoPaths};
use crate::lease::{LeaseTimes, RemoteLease};
use crate::processor::{Limits, MergeQueue};
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

impl QueueRunner {
    /// Open `spec`'s queue and start landing, through PRs on `forge` when
    /// there is one, with the lease timed by `times`, within
    /// [`START_LIMIT`].
    ///
    /// # Errors
    /// The repo, the work folder or the queue file can't be opened, or
    /// that took longer than [`START_LIMIT`].
    pub async fn start(
        spec: RunnerSpec,
        forge: Option<Arc<dyn Forge>>,
        times: LeaseTimes,
    ) -> Result<Self, QueueError> {
        Self::start_within(spec, forge, times, START_LIMIT).await
    }

    /// Start a managed runner that may renew only a live lease transferred
    /// to `spec.owner` at `epoch` (the successor's already-incremented epoch).
    /// It waits without taking a free or expired lease, even on restart.
    ///
    /// # Errors
    /// An invalid runner, epoch or lease lifetime, or as [`Self::start`].
    pub async fn standby(
        spec: RunnerSpec,
        forge: Option<Arc<dyn Forge>>,
        times: LeaseTimes,
        epoch: u64,
    ) -> Result<Self, QueueError> {
        Self::start_scoped(spec, forge, times, START_LIMIT, Some(epoch)).await
    }

    /// [`Self::start`], given up after `limit`. A node starts its runner
    /// under the lock every queue route takes, so a start that hung (a
    /// disk or git that stopped answering) would hang them all, the
    /// in-place restart included.
    ///
    /// # Errors
    /// As [`Self::start`]; [`QueueError::TimedOut`] past `limit`.
    pub async fn start_within(
        spec: RunnerSpec,
        forge: Option<Arc<dyn Forge>>,
        times: LeaseTimes,
        limit: std::time::Duration,
    ) -> Result<Self, QueueError> {
        Self::start_scoped(spec, forge, times, limit, None).await
    }

    pub(super) async fn start_scoped(
        spec: RunnerSpec,
        forge: Option<Arc<dyn Forge>>,
        times: LeaseTimes,
        limit: std::time::Duration,
        epoch: Option<u64>,
    ) -> Result<Self, QueueError> {
        let what = format!("starting the merge queue runner of {}", spec.repo.display());
        tokio::time::timeout(limit, Self::open(spec, forge, times, epoch))
            .await
            .unwrap_or(Err(QueueError::TimedOut { what, after: limit }))
    }

    async fn open(
        spec: RunnerSpec,
        forge: Option<Arc<dyn Forge>>,
        times: LeaseTimes,
        epoch: Option<u64>,
    ) -> Result<Self, QueueError> {
        let repo = RepoPaths::of(&spec.repo).await?.with_work_root(&spec.work);
        let cache = repo.check_cache();
        tokio::fs::create_dir_all(&cache)
            .await
            .map_err(|e| QueueError::io(&cache, e))?;
        if let Some(id) = spec.repository_id {
            drop(crate::forge::destination::verify_push(&repo.top, &spec.remote, id).await?);
        }
        let lease = RemoteLease::new(repo.top.clone(), &spec.remote, &spec.owner, times)
            .with_repository_id(spec.repository_id);
        let lease = Arc::new(match epoch {
            Some(epoch) => lease.with_transfer_epoch(epoch)?,
            None => lease,
        });
        let passed = Arc::new(PassedChecks::default());
        let jail = spec.checks.jail();
        let build = integrators(&repo, &lease, (forge.clone(), jail.clone()), &passed);
        // The runner's clone carries the hub's target in `aura.target`
        // (`aura-engine-cloud`, `clone_script`); the follower picks up a
        // change the hub writes there.
        let follower = TargetFollower::new(repo.top.clone(), build).await;
        let target = follower.target();
        let queue = MergeQueue::open(repo, Arc::new(follower), Limits::default()).await?;
        super::seed::seed_ids(&queue, &queue.repo().top, &spec.remote, &target).await;
        let cancel = CancellationToken::new();
        let (running, token) = (queue.clone(), cancel.clone());
        let task = tokio::spawn(async move { running.run(token).await });
        tracing::info!(repo = %spec.repo.display(), owner = %spec.owner, %target, "Merge queue runner started");
        Ok(Self {
            spec,
            cache,
            queue,
            lease,
            forge,
            times,
            cancel,
            task: Mutex::new(Some(task)),
            preship: Arc::new(
                super::preship::PreshipJobs::new(
                    super::PRESHIP_SLOTS,
                    super::PRESHIP_LIMIT,
                    passed,
                )
                .with_jail(jail),
            ),
        })
    }
}

/// How the runner's queue makes its integrator for a target: fenced on
/// `lease`, checking with the repo's lasting cache, in `jail` when there
/// is one, and skipping what `passed` holds, landing through `forge` when
/// there is one.
fn integrators(
    repo: &RepoPaths,
    lease: &Arc<RemoteLease>,
    (forge, jail): (Option<Arc<dyn Forge>>, Option<CheckJail>),
    passed: &Arc<PassedChecks>,
) -> impl Fn(&str) -> GitIntegrator + Send + Sync + 'static {
    let cache = repo.check_cache().display().to_string();
    let cache_env = ("CARGO_TARGET_DIR".to_string(), cache);
    let (repo, lease, passed) = (repo.clone(), Arc::clone(lease), Arc::clone(passed));
    move |target: &str| {
        let integrator = GitIntegrator::new(repo.clone(), QueueConfig::unchecked(target))
            .with_lease(Arc::clone(&lease))
            .with_check_env(vec![cache_env.clone()])
            .with_check_jail(jail.clone())
            .with_passed_checks(Arc::clone(&passed))
            .owns_clone();
        match &forge {
            Some(forge) => integrator.with_forge(Arc::clone(forge)),
            None => integrator,
        }
    }
}
