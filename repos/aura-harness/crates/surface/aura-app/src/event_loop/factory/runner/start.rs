//! Starting a repo's runner, recycling it, and linking the hub's queue
//! to it.

use super::{cloud, fill_origin, host, lock, status, PollJob, RunnerHook, RESTART_AFTER};
use aura_engine_cloud::github::RepoRef;
use aura_engine_cloud::hub::node_client::NodeHealth;
use aura_engine_cloud::hub::queue_runner::StartedRunner;
use aura_engine_cloud::hub::CloudHub;
use aura_engine_cloud::BootReporter;
use aura_exec_merge_queue::runner::RunnerLink;
use aura_exec_merge_queue::Origin;
use std::sync::Arc;
use std::time::Instant;
use tracing::{debug, info, warn};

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

    /// Start the runner afresh: put its machine to sleep, which ends
    /// whatever it was stuck in whatever its build, and start it again
    /// on the hub's build ([`CloudHub::recycle_queue_runner`]). A runner
    /// whose machine isn't known yet is just started. A failure is
    /// logged and shown; the poll starts it again later.
    pub(super) async fn recycle(&self, job: &PollJob) {
        let Some(cloud) = cloud() else {
            return;
        };
        let machine = lock(&self.status).machine();
        let Some(machine) = machine else {
            self.connect(&cloud, job).await;
            return;
        };
        let Some(repo) = repo_of(job).await else {
            self.show(status::Shown::start_failed);
            return;
        };
        // Nothing is sent to a machine going to sleep; the hub's queue
        // keeps every push, and the new link sends them on.
        let old = self.link.write().await.take();
        let recycled = cloud
            .recycle_queue_runner(
                &machine,
                (&repo, &job.target.target()),
                &self.config,
                &BootReporter::none(),
            )
            .await;
        match recycled {
            Ok(started) => self.link_to(&cloud, started, job).await,
            Err(error) => {
                warn!(%machine, %error, "Could not recycle the merge queue runner; it is started again later");
                self.show(|shown| shown.failed_start(&error.to_string()));
                let awake = !status::is_asleep(cloud.fleet().provider().as_ref(), &machine).await;
                self.relink_awake(old, awake).await;
            }
        }
    }

    /// Replace the runner's machine with a fresh one
    /// ([`CloudHub::replace_queue_runner`]): the supervisor's last step,
    /// once recycles didn't help and its lease shows it stopped. A runner
    /// whose machine isn't known yet is just started. A failure is logged
    /// and shown; the poll starts it again later, and merges wait.
    pub(super) async fn replace(&self, job: &PollJob) {
        let Some(cloud) = cloud() else {
            return;
        };
        let Some(machine) = lock(&self.status).machine() else {
            self.connect(&cloud, job).await;
            return;
        };
        let Some(repo) = repo_of(job).await else {
            self.show(status::Shown::start_failed);
            return;
        };
        // Its lease ran out, so it lands nothing; the hub's queue keeps
        // every push, and the new link sends them on.
        self.link.write().await.take();
        let target = job.target.target();
        let replaced = cloud
            .replace_queue_runner(
                &machine,
                (&repo, &target),
                &self.config,
                &BootReporter::none(),
            )
            .await;
        match replaced {
            Ok(started) => self.link_to(&cloud, started, job).await,
            Err(error) => {
                warn!(%machine, %error, "Could not replace the merge queue runner; it is started again later");
                self.show(|shown| shown.failed_start(&error.to_string()));
            }
        }
    }

    /// Put back the link `old` a failed recycle took, when the runner's
    /// machine is still `awake` (it never went to sleep): the runner goes
    /// on landing, and the hub must go on reading it. Without this the hub
    /// stopped polling a runner that never stopped, queued pushes under
    /// ids of its own that clash with the runner's, and its supervisor
    /// handed the queue back without telling the runner (2026-12-07). A
    /// stop, or a new link, since then wins.
    pub(super) async fn relink_awake(&self, old: Option<Arc<RunnerLink>>, awake: bool) {
        let Some(old) = old.filter(|old| awake && !old.is_stopped()) else {
            return;
        };
        let mut slot = self.link.write().await;
        if slot.is_none() && !lock(&self.status).is_stopped() {
            info!(
                "The merge queue runner's machine never went to sleep; the hub keeps following it"
            );
            *slot = Some(old);
            drop(slot);
            self.wake.notify_one();
        }
    }

    /// Start (or wake and claim again) the runner on `cloud`, and link
    /// the hub's queue to it. A failure is logged and shown on its row;
    /// merges wait for the next try, and an old link keeps polling.
    pub(super) async fn connect(&self, cloud: &Arc<CloudHub>, job: &PollJob) {
        let Some(repo) = repo_of(job).await else {
            warn!(repo = %job.top.display(), "The merge queue runner needs a repo on GitHub; merges wait");
            self.show(status::Shown::start_failed);
            return;
        };
        let boot = BootReporter::none();
        match cloud
            .start_queue_runner(&repo, &job.target.target(), &self.config, &boot)
            .await
        {
            Ok(started) => self.link_to(cloud, started, job).await,
            Err(error) => {
                warn!(%error, "Could not start the merge queue runner; merges wait for the next try");
                self.show(|shown| shown.failed_start(&error.to_string()));
            }
        }
    }

    /// Link the hub's queue to the runner that just `started`. One the
    /// user stopped while it started is stopped again.
    async fn link_to(&self, cloud: &Arc<CloudHub>, started: StartedRunner, job: &PollJob) {
        let build = build_of(&started).await;
        let agents = Arc::clone(&job.agents);
        let fill = Arc::new(move |origin: &Origin| fill_origin(&agents, origin));
        // Checked and linked under the link's lock, which a stop takes
        // too: a stop either finds this link or is seen here.
        let mut slot = self.link.write().await;
        let link = RunnerLink::new(
            Arc::new(started.client),
            job.queue.clone(),
            Arc::clone(&self.lease),
            Arc::clone(&self.gate),
        )
        .with_origins(fill);
        let link = Arc::new(link);
        let machine = started.machine.name;
        if lock(&self.status).is_stopped() {
            link.take_local();
            drop(slot);
            let said = host::stop_runner(cloud, &link, &machine).await;
            info!(%said, "The merge queue runner was stopped while it started");
            return;
        }
        let rates = aura_engine_cloud::cost::CostModel::from_config(cloud.config())
            .rates()
            .clone();
        *super::lock(&self.outdated) = started.outdated;
        *lock(&self.linked_build) = Some(super::update::LinkedBuild {
            node: started.build,
            hub: started.hub_build,
        });
        *lock(&self.drain) = super::update::Drain::default();
        self.show(|shown| {
            shown.built(build);
            shown.started(machine, started.size, &rates);
        });
        *slot = Some(link);
        drop(slot);
        // Poll at once: a runner on a new machine has none of the hub's
        // queue yet, its hold by hand included.
        self.wake.notify_one();
    }
}

/// The build `started`'s node runs, read from its `/health` (logged with
/// when it started); the commit is unknown when it can't be read.
async fn build_of(started: &StartedRunner) -> status::RunnerBuild {
    let health = match started.client.health().await {
        Ok(health) => health,
        Err(error) => {
            debug!(%error, "Could not read the merge queue runner's build");
            NodeHealth::default()
        }
    };
    info!(
        machine = %started.machine.name,
        size = %started.size,
        outdated = %started.outdated_said(),
        git_sha = health.git_sha.as_deref().unwrap_or("unknown"),
        started_at = health.started_at.as_deref().unwrap_or("unknown"),
        machine_booted_at = health.machine_booted_at.as_deref().unwrap_or("unknown"),
        "The merge queue lands on its cloud runner"
    );
    status::RunnerBuild {
        git_sha: health.git_sha,
        outdated: started.outdated.is_some(),
    }
}

/// `job`'s repo on GitHub, when it is on GitHub.
async fn repo_of(job: &PollJob) -> Option<RepoRef> {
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
