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

/// A saved placement never waits on the integration store. Only a new
/// queue with the legacy automatic runner enabled needs a key lookup.
pub(super) async fn initial_cloud<F: std::future::Future<Output = bool>>(
    repo: &RepoPaths,
    enabled: bool,
    configured: impl FnOnce() -> F,
) -> bool {
    match saved_cloud(repo).await {
        Some(cloud) => cloud,
        None => enabled && configured().await,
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
            "runner verified at switch".into()
        } else {
            String::new()
        };
        if let Err(why) = save_preference(repo, self.cloud).await {
            if self.cloud {
                self.handoff.push_str(&format!(
                    "; restart preference not saved: {why}; do not repeat transfer"
                ));
            } else {
                self.handoff = format!("local requested; restart preference not saved: {why}");
                return Err(self.line());
            }
        }
        Ok(self.line())
    }

    pub(super) fn line(&self) -> String {
        let requested = if self.cloud { "cloud" } else { "local" };
        let handoff = if self.handoff.is_empty() {
            if self.cloud {
                "readiness not verified"
            } else if self.effective == requested {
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
        let generation = self
            .stop_generation
            .load(std::sync::atomic::Ordering::SeqCst);
        let _operation = self.operation.lock().await;
        let mut view = self.current_placement();
        if let Some(to_cloud) = requested {
            view.effective = "checking".into();
            view.cloud = to_cloud;
            view.handoff = "in progress".into();
            self.publish_placement(&view);
            let _submissions = self.submissions.write().await;
            let result = if to_cloud {
                let result = self.to_cloud(job, user_requested, generation).await;
                if user_requested {
                    job.queue.drain_for(Duration::ZERO);
                }
                result
            } else {
                let lease = self.recovery_lease(user_requested).await;
                self.to_local(&job.queue, lease.as_ref())
                    .await
                    .map(|()| None)
            };
            // Managed verification already read Git after the fenced page. A second
            // status query cannot improve that proof or undo a completed switch.
            let result = match result {
                Ok(Some(seen)) => {
                    view.effective = self.owner_label(&seen);
                    Ok(())
                }
                other => {
                    let observed = self.lease.seen().await;
                    view.effective = self.effective(&observed);
                    other.and_then(|_| {
                        if to_cloud && !self.linked_owner(&observed) {
                            return Err("runner answered but ownership is now unconfirmed; inspect Git before proceeding; do not repeat transfer".into());
                        }
                        Ok(())
                    })
                }
            };
            let result = view.finish(job.queue.repo(), result).await;
            self.publish_placement(&view);
            self.wake.notify_one();
            return result;
        }
        view.effective = self.effective(&self.lease.seen().await);
        self.publish_placement(&view);
        Ok(view.line())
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

    fn linked_owner(&self, observed: &Result<LeaseSeen, QueueError>) -> bool {
        matches!(observed, Ok(LeaseSeen::Live {owner, until}) if *until > chrono::Utc::now()
            && lock(&self.status).machine().is_some_and(|name| *owner == format!("runner:{name}")))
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
        user_requested: bool,
        generation: u64,
    ) -> Result<Option<LeaseSeen>, String> {
        if let Some(link) = self.link.read().await.as_ref() {
            return self.verify_link(job, link, generation).await.map(Some)
                .map_err(|why| format!("linked runner readiness unconfirmed: {why}; inspect ownership before proceeding"));
        }
        let cloud = cloud().ok_or("cloud hub unavailable")?;
        if cloud.managed_fleet() {
            if !user_requested {
                return Err("only a desktop user can request a managed queue transfer".into());
            }
            return self.move_managed(&cloud, job, generation).await.map(Some);
        }
        self.legacy_handoff(job, &cloud).await.map(|()| None)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn forbidden_stage_leaves_cloud_requested_but_local_effective_on_restart() {
        let dir = tempfile::tempdir().unwrap();
        let (_, repo) = super::super::tests::hook_in(dir.path());
        save_preference(&repo, true).await.unwrap();
        let mut view = Placement {
            cloud: true,
            effective: "local".into(),
            handoff: String::new(),
        };
        let line = view
            .finish(&repo, Err("stage HTTP 403".into()))
            .await
            .unwrap_err();
        assert!(line.contains("stage HTTP 403"));
        view.cloud = saved_cloud(&repo).await.unwrap();
        view.handoff.clear();
        assert_eq!(
            view.line(),
            "Requested: cloud; effective: local; handoff: readiness not verified"
        );
    }

    #[tokio::test]
    async fn git_alone_never_confirms_or_persists_a_switch() {
        let dir = tempfile::tempdir().unwrap();
        let (hook, repo) = super::super::tests::hook_in(dir.path());
        let owner = "runner:aura-queue-1234abcd-4321aaaa";
        let seen = Ok(LeaseSeen::Live {
            owner: owner.into(),
            until: chrono::DateTime::<chrono::Utc>::MAX_UTC,
        });
        let mut view = Placement {
            cloud: true,
            effective: hook.effective(&seen),
            handoff: String::new(),
        };
        assert!(!hook.linked_owner(&seen));
        assert!(view.line().contains(owner));
        assert!(view.line().contains("readiness not verified"));
        save_preference(&repo, false).await.unwrap();
        let line = view
            .finish(
                &repo,
                Err("Git lease transferred; readiness unconfirmed".into()),
            )
            .await
            .unwrap_err();
        assert_eq!(view.line(), line);
        assert!(line.contains("readiness unconfirmed"));
        assert_eq!(saved_cloud(&repo).await, Some(false));
    }

    #[tokio::test]
    async fn failed_restart_preference_does_not_reclassify_a_verified_transfer() {
        let dir = tempfile::tempdir().unwrap();
        let (_, repo) = super::super::tests::hook_in(dir.path());
        let mut view = Placement {
            cloud: true,
            effective: "cloud (runner:verified)".into(),
            handoff: String::new(),
        };
        save_preference(&repo, false).await.unwrap();
        let blocked = repo
            .queue_dir()
            .join(PREFERENCE)
            .with_extension("placement.tmp");
        tokio::fs::create_dir(&blocked).await.unwrap();
        let warning = view.finish(&repo, Ok(())).await.unwrap();
        assert!(warning.contains("runner verified at switch"));
        assert!(warning.contains("restart preference not saved"));
        assert!(warning.contains("do not repeat transfer"));
        assert_eq!(view.line(), warning);
        assert_eq!(saved_cloud(&repo).await, Some(false));
        tokio::fs::remove_dir(blocked).await.unwrap();
        let success = view.finish(&repo, Ok(())).await.unwrap();
        assert!(success.ends_with("runner verified at switch"));
        assert_eq!(saved_cloud(&repo).await, Some(true));
    }
}
