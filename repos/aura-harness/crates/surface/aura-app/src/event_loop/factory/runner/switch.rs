//! Explicit placement is a request, never proof of ownership. Only a read
//! of the landing lease names an effective runner. Failed calls retain
//! their diagnosis, including when the release reply was lost.
use super::{cloud, lock, status, LinkState, PollJob, RepoPaths, RunnerHook};
use aura_exec_merge_queue::lease::LeaseSeen;
use std::sync::atomic::Ordering;
use std::time::Duration;

const PREFERENCE: &str = "merge-queue.placement";
const DRAIN: Duration = Duration::from_secs(600);

pub(super) async fn saved_cloud(repo: &RepoPaths) -> Option<bool> {
    let path = repo.queue_dir().join(PREFERENCE);
    match tokio::fs::read(&path).await {
        Ok(data) if data == b"local" => Some(false),
        Ok(data) if data == b"cloud" => Some(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        _ => {
            tracing::warn!(path = %path.display(), "Unreadable runner placement; not starting a cloud machine");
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
    async fn effective(&self) -> String {
        self.lease.seen().await.map_or_else(
            |error| format!("unknown ({error})"),
            |seen| self.owner_label(&seen),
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
    ) -> Result<String, String> {
        let _operation = self.operation.lock().await;
        let effective = self.effective().await;
        let mut view = lock(&self.placement).clone().unwrap_or_else(|| Placement {
            cloud: !lock(&self.status).is_stopped(),
            effective: String::new(),
            handoff: String::new(),
        });
        view.effective = effective;
        if let Some(to_cloud) = requested {
            view.cloud = to_cloud;
            view.handoff = "in progress".into();
            self.publish_placement(&view);
            let _submissions = self.submissions.write().await;
            let result = if to_cloud {
                self.to_cloud(job).await
            } else {
                self.to_local().await
            };
            let result = match result {
                Ok(()) => save_preference(job.queue.repo(), to_cloud).await,
                Err(error) => Err(error),
            };
            view.effective = self.effective().await;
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

    async fn to_local(&self) -> Result<(), String> {
        let mut slot = self.link.write().await;
        if let Some(link) = slot.as_ref() {
            link.switch_local().await?;
        } else if !lock(&self.status).is_stopped() {
            // Silence does not prove a runner absent: its queue can
            // contain work the hub has not seen yet.
            return Err(
                "no linked cloud runner to drain and reconcile; retry once connected".into(),
            );
        }
        slot.take();
        self.show(|shown| shown.stopped(None));
        self.gate.store(true, Ordering::SeqCst);
        Ok(())
    }

    async fn to_cloud(&self, job: &PollJob) -> Result<(), String> {
        let cloud = cloud().ok_or("cloud hub unavailable")?;
        if !lock(&self.status).is_stopped()
            && self.link.read().await.is_some()
            && !self.lease.holds().await
        {
            return if self.effective().await == "cloud" {
                Ok(())
            } else {
                Err("cloud lease not confirmed; retry after next poll".into())
            };
        }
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
        self.connect(&cloud, job).await;
        let result = if let Some(link) = self.link.read().await.as_ref() {
            if job.queue.drained() && link.poll(super::POLL_PAGE).await.state == LinkState::Runner {
                Ok(())
            } else {
                Err(link.last_error().unwrap_or_else(|| {
                    "journal transfer not acknowledged; inspect status and retry".into()
                }))
            }
        } else {
            self.show(|shown| shown.stopped(None));
            Err("cloud start failed; local ownership was not released".into())
        };
        job.queue.drain_for(Duration::ZERO);
        result
    }
}

async fn save_preference(repo: &RepoPaths, cloud: bool) -> Result<(), String> {
    let path = repo.queue_dir().join(PREFERENCE);
    let aside = path.with_extension("placement.tmp");
    tokio::fs::write(&aside, if cloud { "cloud" } else { "local" })
        .await
        .map_err(|error| format!("could not save placement: {error}"))?;
    tokio::fs::rename(aside, path)
        .await
        .map_err(|error| format!("could not commit placement: {error}"))
}
