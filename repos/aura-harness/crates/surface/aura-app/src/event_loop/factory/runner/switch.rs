//! Explicit placement is a request, never proof of ownership. Only a read
//! of the landing lease names an effective runner. Failed calls retain
//! their diagnosis, including when the release reply was lost.
use super::local::FILE as LOCAL_FILE;
use super::{cloud, lock, status, MergeQueue, PlacementMode, PollJob, RepoPaths, RunnerHook};
use aura_engine_cloud::{BootReporter, BootStage};
use aura_exec_merge_queue::lease::LeaseSeen;
use aura_exec_merge_queue::{QueueError, QueueState, QUEUE_FILE};
use std::time::Duration;

const PREFERENCE: &str = "merge-queue.placement";
/// Longest a move to the cloud holds the local queue for its run to end.
pub(in crate::event_loop::factory) const DRAIN: Duration = Duration::from_secs(600);

/// A saved placement never waits on the integration store. Only a new
/// queue with the legacy automatic runner enabled needs a key lookup.
pub(super) async fn initial_placement<F: std::future::Future<Output = bool>>(
    repo: &RepoPaths,
    cloud_hub: bool,
    enabled: bool,
    configured: impl FnOnce() -> F,
) -> PlacementMode {
    if cloud_hub {
        return PlacementMode::Follower;
    }
    match saved_cloud(repo).await {
        Some(cloud) => cloud.into(),
        None => (enabled && configured().await).into(),
    }
}

/// The saved choice: local while main's `merge-queue.local` marker
/// exists (it wins, as the HOST tab's Stop writes it too), cloud when an
/// explicit request saved it, else `None`: the settings decide.
pub(super) async fn saved_cloud(repo: &RepoPaths) -> Option<bool> {
    let dir = repo.queue_dir();
    if tokio::fs::try_exists(dir.join(LOCAL_FILE))
        .await
        .unwrap_or(true)
    {
        return Some(false);
    }
    match tokio::fs::read(dir.join(PREFERENCE)).await {
        Ok(data) if data == b"cloud" => Some(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        _ => {
            tracing::warn!(repo = %repo.top.display(), "Unreadable runner placement; not starting a cloud machine");
            Some(false)
        }
    }
}

#[derive(Clone)]
pub(super) struct Placement {
    cloud: bool,
    effective: String,
    handoff: String,
}

impl Placement {
    async fn finish(
        &mut self,
        repo: &RepoPaths,
        result: Result<(), String>,
    ) -> Result<String, String> {
        if let Err(why) = result {
            self.handoff = why;
            return Err(self.line());
        }
        // Persistence is not a second commit point. An error here must not
        // turn a verified cloud switch into a request to transfer again.
        self.handoff = if self.cloud {
            "Cloud runner connected.".into()
        } else {
            String::new()
        };
        if let Err(why) = save_preference(repo, self.cloud).await {
            self.handoff
                .push_str(&format!(" Could not save this choice for restart. {why}"));
            if !self.cloud {
                return Err(self.line());
            }
        }
        Ok(self.line())
    }

    pub(super) fn line(&self) -> String {
        if self.effective == "checking" {
            return if self.cloud {
                "Connecting to Cloud…"
            } else {
                "Switching to local…"
            }
            .into();
        }
        if self.cloud && self.effective.starts_with("cloud") {
            return if self.handoff.is_empty() {
                format!("Waiting for {} to confirm the connection.", self.effective)
            } else {
                self.handoff.clone()
            };
        }
        if self.handoff.is_empty() {
            return match (self.cloud, self.effective.as_str()) {
                (false, "local") => "Merges run locally.".into(),
                (true, "local") => "Merges still run locally. Waiting for Cloud.".into(),
                _ => format!("Current runner is {}.", self.effective),
            };
        }
        format!(
            "Current runner is {}. {}",
            self.effective,
            self.handoff.trim()
        )
    }
}

impl RunnerHook {
    fn effective(&self, lease: &Result<LeaseSeen, QueueError>) -> String {
        lease.as_ref().map_or_else(
            |error| format!("unknown ({error})"),
            |seen| self.owner_label(seen),
        )
    }

    fn owner_label(&self, seen: &LeaseSeen) -> String {
        match seen {
            LeaseSeen::Live { until, .. } if *until <= chrono::Utc::now() => {
                "expired (skew hold)".into()
            }
            LeaseSeen::Live { owner, .. } if super::managed::candidate_owner(owner) => {
                format!("cloud ({owner})")
            }
            LeaseSeen::Live { owner, .. } if owner == self.lease.owner() => "local".into(),
            LeaseSeen::Live { owner, .. }
                if lock(&self.status)
                    .machine()
                    .is_some_and(|machine| *owner == format!("runner:{machine}")) =>
            {
                "cloud".into()
            }
            LeaseSeen::Live { owner, .. } => format!("other owner ({owner})"),
            LeaseSeen::None | LeaseSeen::Expired { .. } => "none".into(),
        }
    }

    pub(in crate::event_loop::factory) async fn switch(
        &self,
        job: &PollJob,
        requested: Option<bool>,
        user_requested: bool,
        progress: &mut super::Progress,
    ) -> Result<String, String> {
        let generation = self
            .stop_generation
            .load(std::sync::atomic::Ordering::SeqCst);
        let _operation = self.operation.lock().await;
        let mut view = self.current_placement();
        if let Some(to_cloud) = requested {
            let slot = if user_requested || !to_cloud {
                Some(self.replace_intent().await?)
            } else {
                None
            };
            view.effective = "checking".into();
            view.cloud = to_cloud;
            view.handoff = "in progress".into();
            self.publish_placement(&view);
            let _submissions = self.submissions.write().await;
            let result = if to_cloud {
                self.to_cloud(job, slot.as_ref(), generation, progress)
                    .await
            } else {
                let lease = self.recovery_lease(user_requested).await;
                self.to_local(&job.queue, lease.as_ref())
                    .await
                    .map(|()| None)
            };
            return self.finish_switch(job, view, result).await;
        }
        // Status queries never replace a verified link's live display.
        let seen = self.lease.seen().await;
        if let Ok(LeaseSeen::Live { owner, until }) = &seen {
            if *until > chrono::Utc::now() && self.link.read().await.is_some() {
                let status = lock(&self.status);
                if status
                    .machine()
                    .is_some_and(|name| owner.strip_prefix("runner:") == Some(name.as_str()))
                {
                    return Ok(status.line());
                }
            }
        }
        let current = self.effective(&seen);
        if view.effective != current {
            view.handoff.clear();
            view.effective = current;
        }
        Ok(view.line())
    }

    // Deferred and immediate requests publish exactly the same Git-backed
    // outcome. Only a verified placement changes the restart preference.
    async fn finish_switch(
        &self,
        job: &PollJob,
        mut view: Placement,
        result: Result<Option<LeaseSeen>, String>,
    ) -> Result<String, String> {
        // A confirmed successor is already the sole writer. A delayed
        // status page is progress, not another transfer or a failed switch.
        if view.cloud && result.is_err() && self.awaiting_verification() {
            if let Ok(Some(record)) = self.lease.peek().await {
                if self.connecting_to(&record) {
                    view.effective = format!("cloud ({})", record.owner);
                    view.handoff = "Cloud owns the queue. Reconnecting automatically.".into();
                    self.publish_placement(&view);
                    return Ok(view.line());
                }
            }
        }
        // A verified cloud link already includes a fresh Git read.
        let result = match result {
            Ok(Some(seen)) => {
                view.effective = self.owner_label(&seen);
                Ok(())
            }
            other => {
                view.effective = self.effective(&self.lease.seen().await);
                other.and_then(|_| {
                    if view.cloud {
                        Err("Waiting for the cloud runner to confirm the connection.".into())
                    } else {
                        Ok(())
                    }
                })
            }
        };
        let result = view.finish(job.queue.repo(), result).await;
        self.publish_placement(&view);
        self.wake.notify_one();
        result
    }

    fn current_placement(&self) -> Placement {
        lock(&self.placement).clone().unwrap_or_else(|| Placement {
            cloud: !lock(&self.status).is_stopped(),
            effective: String::new(),
            handoff: String::new(),
        })
    }

    async fn recovery_lease(&self, user_requested: bool) -> Option<LeaseSeen> {
        if user_requested {
            match self.lease.seen().await {
                Ok(seen) => Some(seen),
                Err(error) => {
                    tracing::warn!(%error, "Cannot verify expired runner for local recovery");
                    None
                }
            }
        } else {
            None
        }
    }

    fn publish_placement(&self, view: &Placement) {
        *lock(&self.placement) = Some(view.clone());
        self.changed.notify_one();
    }

    pub(super) async fn to_local(
        &self,
        queue: &MergeQueue,
        user_lease: Option<&LeaseSeen>,
    ) -> Result<(), String> {
        let mut slot = self.link.write().await;
        if let Some(link) = slot.as_ref() {
            link.switch_local().await?;
        } else if self.unresolved_transfer().await {
            return Err(
                "local admission closed; verify ownership and reconcile the runner first".into(),
            );
        } else if !lock(&self.status).is_stopped() {
            // A turnover hold can prevent the first link after a restart.
            // Like the instance's Stop, a user's local request can resume the
            // journal, but only after the old runner's lease (including skew)
            // expired. Opening the gate still requires a fenced claim to land.
            let expired_runner = matches!(
                user_lease,
                Some(LeaseSeen::Expired { owner, .. }) if owner.starts_with("runner:")
            );
            if !expired_runner || lock(&self.status).machine().is_some() {
                return Err(
                    "no linked cloud runner to drain and reconcile; retry once connected".into(),
                );
            }
            // entries() may fall back to a stale display cache. Require the
            // actual journal, without repairing or replacing it on read.
            let bytes = tokio::fs::read(queue.repo().queue_dir().join(QUEUE_FILE))
                .await
                .map_err(|e| format!("cannot read the local queue: {e}"))?;
            let journal: QueueState = serde_json::from_slice(&bytes)
                .map_err(|e| format!("cannot verify the local queue: {e}"))?;
            if journal.running().is_some() || !journal.has_queued() {
                return Err("local recovery requires waiting work and no unresolved run".into());
            }
            queue.own_claims();
        }
        slot.take();
        self.local_token().cancel();
        self.show(status::Shown::stopped);
        self.open_gate();
        Ok(())
    }

    async fn to_cloud(
        &self,
        job: &PollJob,
        slot: Option<&super::intent::Slot>,
        generation: u64,
        progress: &mut super::Progress,
    ) -> Result<Option<LeaseSeen>, String> {
        if let Some(link) = self.link.read().await.as_ref() {
            progress.step(BootStage::Readiness, "Verifying the connected runner");
            return self.verify_link(job, link, generation).await.map(Some);
        }
        let cloud = cloud().ok_or("cloud hub unavailable")?;
        if cloud.managed_fleet() {
            let slot = slot.ok_or("only a desktop user can request a managed queue transfer")?;
            if self.awaiting_verification() {
                progress.step(BootStage::Readiness, "Checking the runner after handoff");
                return self
                    .retry_page(job, &cloud, cloud.runner_account(), Some(generation))
                    .await
                    .map(Some);
            }
            return self
                .move_managed(&cloud, job, generation, slot, None, progress)
                .await
                .map(Some);
        }
        Err("Cloud handoff requires the managed fleet. Local ownership is unchanged.".into())
    }

    pub(super) async fn reconcile_page(
        &self,
        job: &PollJob,
        cloud: &super::CloudHub,
        account: Option<String>,
    ) -> Result<(), String> {
        let _operation = self.operation.lock().await;
        if !self.awaiting_verification() {
            return Ok(());
        }
        let _slot = self.lock_intent().await?;
        let _submissions = self.submissions.write().await;
        let seen = self.retry_page(job, cloud, account, None).await?;
        self.connected(job, seen).await
    }

    // A successful retry, including a restart with an old Local preference,
    // must clear any earlier error and persist the verified destination.
    pub(super) async fn connected(&self, job: &PollJob, seen: LeaseSeen) -> Result<(), String> {
        let mut view = self.current_placement();
        view.cloud = true;
        self.finish_switch(job, view, Ok(Some(seen)))
            .await
            .map(|_| ())
    }

    pub(super) async fn retry_managed(
        &self,
        job: &PollJob,
        cloud: &super::CloudHub,
        generation: u64,
        slot: &super::intent::Slot,
        intent: &super::intent::Intent,
    ) -> Result<(), String> {
        let _submissions = self.submissions.write().await;
        let mut view = self.current_placement();
        view.cloud = true;
        let result = self
            .move_managed(
                cloud,
                job,
                generation,
                slot,
                Some(intent),
                &mut super::Progress::new(&BootReporter::none()),
            )
            .await;
        self.finish_switch(job, view, result.map(Some))
            .await
            .map(|_| ())
    }
}

pub(super) async fn save_preference(repo: &RepoPaths, cloud: bool) -> Result<(), String> {
    let dir = repo.queue_dir();
    let local = dir.join(LOCAL_FILE);
    let path = dir.join(PREFERENCE);
    let failed = |what: &str, error: std::io::Error| format!("could not {what}: {error}");
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| failed("save placement", e))?;
    if !cloud {
        tokio::fs::write(&local, b"local\n")
            .await
            .map_err(|e| failed("save placement", e))?;
        return remove(&path)
            .await
            .map_err(|e| failed("clear placement", e));
    }
    let aside = path.with_extension("placement.tmp");
    tokio::fs::write(&aside, "cloud")
        .await
        .map_err(|e| failed("save placement", e))?;
    tokio::fs::rename(aside, &path)
        .await
        .map_err(|e| failed("commit placement", e))?;
    remove(&local)
        .await
        .map_err(|e| failed("clear local choice", e))
}

async fn remove(path: &std::path::Path) -> std::io::Result<()> {
    match tokio::fs::remove_file(path).await {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests;
