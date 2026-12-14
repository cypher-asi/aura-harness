//! Explicit placement is a request, never proof of ownership. Only a read
//! of the landing lease names an effective runner. Failed calls retain
//! their diagnosis, including when the release reply was lost.
use super::local::FILE as LOCAL_FILE;
use super::{cloud, lock, status, LinkState, MergeQueue, PollJob, RepoPaths, RunnerHook};
use aura_exec_merge_queue::lease::LeaseSeen;
use aura_exec_merge_queue::{QueueError, QueueState, QUEUE_FILE};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

const PREFERENCE: &str = "merge-queue.placement";
/// Longest a move to the cloud holds the local queue for its run to end.
pub(in crate::event_loop::factory) const DRAIN: Duration = Duration::from_secs(600);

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
    pub(super) fn line(&self) -> String {
        let requested = if self.cloud { "cloud" } else { "local" };
        let handoff = if self.handoff.is_empty() {
            if self.effective == requested {
                "confirmed"
            } else {
                "awaiting requested lease"
            }
        } else {
            &self.handoff
        };
        format!(
            "Requested: {requested}; effective: {}; handoff: {handoff}",
            self.effective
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

    pub(super) async fn refresh_effective(&self, lease: &mut super::facts::LeaseRead) {
        if lock(&self.placement).is_none() {
            return;
        }
        let effective = lease
            .read(&self.lease)
            .await
            .map_or_else(|| "unknown".into(), |seen| self.owner_label(&seen));
        if let Some(view) = lock(&self.placement).as_mut() {
            if view.effective != effective {
                view.effective = effective;
                self.changed.notify_one();
            }
        }
    }

    pub(in crate::event_loop::factory) async fn switch(
        &self,
        job: &PollJob,
        requested: Option<bool>,
        user_requested: bool,
    ) -> Result<String, String> {
        let _operation = self.operation.lock().await;
        let lease = self.lease.seen().await;
        let mut view = lock(&self.placement).clone().unwrap_or_else(|| Placement {
            cloud: !lock(&self.status).is_stopped(),
            effective: String::new(),
            handoff: String::new(),
        });
        view.effective = self.effective(&lease);
        if let Some(to_cloud) = requested {
            view.cloud = to_cloud;
            view.handoff = "in progress".into();
            self.publish_placement(&view);
            let _submissions = self.submissions.write().await;
            let result = if to_cloud {
                self.to_cloud(job, user_requested).await
            } else {
                let user_lease = if user_requested { lease.ok() } else { None };
                self.to_local(&job.queue, user_lease.as_ref()).await
            };
            let result = match result {
                Ok(()) => save_preference(job.queue.repo(), to_cloud).await,
                Err(error) => Err(error),
            };
            view.effective = self.effective(&self.lease.seen().await);
            view.handoff = result
                .as_ref()
                .err()
                .map_or_else(String::new, |why| format!("not completed: {why}"));
            self.publish_placement(&view);
            self.wake.notify_one();
            return result.map(|()| view.line()).map_err(|_| view.line());
        }
        self.publish_placement(&view);
        Ok(view.line())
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

    async fn to_cloud(&self, job: &PollJob, user_requested: bool) -> Result<(), String> {
        let cloud = cloud().ok_or("cloud hub unavailable")?;
        if !lock(&self.status).is_stopped()
            && self.link.read().await.is_some()
            && !self.lease.holds().await
        {
            return if self.effective(&self.lease.seen().await) == "cloud" {
                Ok(())
            } else {
                Err("cloud lease not confirmed; retry after next poll".into())
            };
        }
        if cloud.managed_fleet() {
            if !user_requested {
                return Err("only a desktop user can request a managed queue transfer".into());
            }
            let result = self.move_managed(&cloud, job).await;
            job.queue.drain_for(Duration::ZERO);
            return result;
        }
        self.legacy_handoff(job, &cloud).await
    }

    async fn legacy_handoff(
        &self,
        job: &PollJob,
        cloud: &std::sync::Arc<super::CloudHub>,
    ) -> Result<(), String> {
        if !self.lease.holds().await {
            return Err("awaiting local landing lease before transferring the journal".into());
        }
        // Unlike a queue hold, this admits no new processor step; it
        // does not change the operator's pause or reorder waiting work.
        if !job.queue.drain_for(DRAIN) {
            return Err("local run is finishing; retry after it drains".into());
        }
        let _reservation = job
            .queue
            .reserve_drained()
            .ok_or("local drain no longer holds")?;
        self.show(status::Shown::resumed);
        self.connect(cloud, job).await;
        let result = if let Some(link) = self.link.read().await.as_ref() {
            if job.queue.drained() && link.poll(super::POLL_PAGE).await.state == LinkState::Runner {
                Ok(())
            } else {
                Err(link.last_error().unwrap_or_else(|| {
                    "journal transfer not acknowledged; inspect status and retry".into()
                }))
            }
        } else {
            self.show(status::Shown::stopped);
            Err("cloud start failed; local ownership was not released".into())
        };
        job.queue.drain_for(Duration::ZERO);
        if result.is_ok() {
            *lock(&self.local) = CancellationToken::new();
            self.resume.notify_one();
        } else if self.local_token().is_cancelled() {
            // Nothing polls a link while merges land here by request; the
            // hub kept the lease, so tearing the link down keeps them here.
            self.stop_here().await;
        }
        result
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
