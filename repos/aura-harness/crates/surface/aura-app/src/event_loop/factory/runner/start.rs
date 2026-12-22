//! Link only a verified incumbent without changing ownership.

use super::{cloud, fill_origin, lock, status, PollJob, RunnerHook, RESTART_AFTER};
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::queue_runner::StartedRunner;
use aura_engine_cloud::hub::CloudHub;
use aura_engine_cloud::BootReporter;
use aura_exec_merge_queue::runner::RunnerLink;
use aura_exec_merge_queue::Origin;
use std::sync::Arc;
use std::time::Instant;
use tracing::warn;

impl RunnerHook {
    /// Give the runner up now, for the repo at `top`, its new target
    /// `target`: its clone's setting, which its queue follows on its next
    /// turn. Best effort: a runner not up yet gets it with its clone at
    /// its next start; a failure is logged.
    pub(in crate::event_loop::factory) async fn push_target(
        &self,
        top: &std::path::Path,
        target: &str,
    ) {
        let machine = lock(&self.status).machine();
        let (Some(cloud), Some(machine)) = (cloud(), machine) else {
            return;
        };
        let Some(repo) = repo_at(top).await else {
            return;
        };
        if let Err(error) = cloud.set_runner_target(&machine, &repo, target).await {
            warn!(%machine, %target, %error, "Could not give the merge queue runner its new target branch");
        }
    }

    /// Start the runner on the cloud hub, `tried` now. Without the hub
    /// nothing is tried yet: attaching it wakes the poll
    /// ([`super::attach_cloud`]). One long in coming since the queue
    /// `opened` may never come, so the user is told.
    pub(super) async fn try_start(
        &self,
        job: &PollJob,
        tried: &mut Option<Instant>,
        opened: Instant,
    ) {
        match cloud() {
            Some(cloud) => {
                *tried = Some(Instant::now());
                self.connect(&cloud, job).await;
            }
            None if opened.elapsed() >= RESTART_AFTER => self.show(status::Shown::start_failed),
            None => {}
        }
    }

    /// The link write lock serializes this check with explicit stops.
    pub(super) fn may_attach(&self, slot: Option<&RunnerLink>) -> bool {
        slot.is_none()
            && !lock(&self.status).is_stopped()
            && !self.local_token().is_cancelled()
            && !self.gate.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Reconnect to a verified incumbent on `cloud`, and link
    /// the hub's queue to it. A failure is logged and shown on its row;
    /// merges wait for the next try, and an old link keeps polling.
    pub(super) async fn connect(&self, cloud: &Arc<CloudHub>, job: &PollJob) {
        if !cloud.managed_fleet() || !self.may_attach(self.link.read().await.as_deref()) {
            self.handoff_held();
            return;
        }
        let Some(repo) = repo_of(job).await else {
            warn!(repo = %job.top.display(), "The merge queue runner needs a repo on GitHub; merges wait");
            self.show(status::Shown::start_failed);
            return;
        };
        let target = job.target.target();
        match self.lease.peek().await {
            Ok(Some(record)) if super::managed::candidate_owner(&record.owner) => {
                if let Err(error) = self
                    .resume_managed(cloud, job, &repo, &target, &record)
                    .await
                {
                    self.reconnect_failed(&error);
                }
                return;
            }
            Err(error) => {
                self.reconnect_failed(&format!("cannot read runner lease: {error}"));
                return;
            }
            Ok(_) => {}
        }
        let boot = BootReporter::none();
        match cloud
            .start_queue_runner(&repo, &target, &self.config, &boot)
            .await
        {
            Ok(started) if target == job.target.target() => {
                self.link_to(cloud, started, job, &target).await;
            }
            Ok(_) => self.reconnect_failed("queue target changed during reconnect"),
            Err(error) => self.reconnect_failed(&error.to_string()),
        }
    }

    fn reconnect_failed(&self, why: &str) {
        warn!(%why, "Runner could not be verified; leaving ownership unchanged");
        self.show(|shown| {
            shown.failed_start(why);
            shown.troubled(Some(why.to_owned()));
        });
    }

    /// A concurrent stop wins without stopping the incumbent or opening
    /// the takeover gate. Never replace a link, even if it looks unhealthy.
    async fn link_to(
        &self,
        cloud: &Arc<CloudHub>,
        started: StartedRunner,
        job: &PollJob,
        target: &str,
    ) {
        let mut slot = self.link.write().await;
        if !self.may_attach(slot.as_deref()) {
            return;
        }
        let record = match self.lease.peek().await {
            Ok(record) => record,
            Err(error) => {
                self.reconnect_failed(&format!("cannot verify runner lease: {error}"));
                return;
            }
        };
        if !self.may_attach(slot.as_deref())
            || job.quit.is_cancelled()
            || job.target.target() != target
        {
            self.handoff_held();
            return;
        }
        if let Err(error) = cloud.verify_incumbent(&started, record.as_ref()) {
            self.reconnect_failed(&error.to_string());
            return;
        }
        *lock(&self.outdated) = started.outdated;
        self.install_link(
            cloud,
            started.machine.name,
            started.size,
            Arc::new(started.client),
            job,
            &mut slot,
        );
    }

    pub(super) fn install_link(
        &self,
        cloud: &CloudHub,
        machine: String,
        size: aura_config::MachineSize,
        client: Arc<dyn aura_exec_merge_queue::runner::RunnerApi>,
        job: &PollJob,
        slot: &mut Option<Arc<RunnerLink>>,
    ) {
        let agents = Arc::clone(&job.agents);
        let fill = Arc::new(move |origin: &Origin| fill_origin(&agents, origin));
        let link = RunnerLink::new(
            client,
            job.queue.clone(),
            Arc::clone(&self.lease),
            Arc::clone(&self.gate),
        )
        .with_origins(fill);
        let link = Arc::new(link);
        let rates = aura_engine_cloud::cost::CostModel::from_config(cloud.config())
            .rates()
            .clone();
        // No build comparison: that would trigger a snapshot sidecar rebuild.
        *lock(&self.linked_build) = None;
        *lock(&self.drain) = super::update::Drain::default();
        self.show(|shown| {
            shown.built(status::RunnerBuild {
                git_sha: None,
                outdated: false,
            });
            shown.started(machine, size, &rates);
        });
        *slot = Some(link);
        // Resume normal polling only after verification.
        self.wake.notify_one();
    }
}

/// `job`'s repo on GitHub, when it is on GitHub.
pub(super) async fn repo_of(job: &PollJob) -> Option<RepoRef> {
    repo_at(&job.top).await
}

/// The repo at `top` on GitHub, when it is on GitHub.
async fn repo_at(top: &std::path::Path) -> Option<RepoRef> {
    let slug = aura_exec_merge_queue::forge::origin_slug(top).await?;
    Some(RepoRef {
        owner: slug.owner,
        name: slug.name,
    })
}
