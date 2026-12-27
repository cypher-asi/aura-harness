//! Poll the current owner or look for a verified incumbent. Never recycle,
//! drain, upgrade, replace or hand over from a monitor tick.
use super::*;
use aura_exec_merge_queue::lease::LeaseSeen;
use tokio::time::Instant;

#[derive(Default)]
struct Retry {
    next: Option<Instant>,
}

impl Retry {
    fn due(&self) -> bool {
        self.next.is_none_or(|at| Instant::now() >= at)
    }

    fn attempted(&mut self) {
        self.next = Some(Instant::now() + RETRY_AFTER);
    }

    fn pause(&self, normal: Duration) -> Duration {
        let remaining = self.next.map_or(RETRY_AFTER, |at| {
            at.saturating_duration_since(Instant::now())
        });
        normal.min(remaining)
    }
}

impl RunnerHook {
    pub(in crate::event_loop::factory) async fn run(self: Arc<Self>, job: PollJob) {
        // A desktop can exit after the Git write but before saving Cloud.
        // A preference cannot override a live owner. Use the ordinary,
        // authenticated reconnect path and never stage on startup.
        if self.local_token().is_cancelled() {
            tokio::select! {
                () = job.quit.cancelled() => return,
                () = self.restore_owner() => {}
            }
        }
        loop {
            let local = self.local_token();
            if !local.is_cancelled() {
                tokio::select! {
                    biased;
                    () = job.quit.cancelled() => return,
                    () = local.cancelled() => continue,
                    () = self.run_cloud(&job) => return,
                }
            }
            // Never cancel a desktop lease transfer midway through its CAS.
            tokio::select! {
                biased;
                () = job.quit.cancelled() => return,
                () = self.resume.notified() => {}
                () = tokio::time::sleep(Duration::from_secs(5)) => {
                    if let Err(error) = self.reconcile(&job).await {
                        warn!(%error, "Deferred desktop handoff");
                    }
                }
            }
        }
    }

    pub(super) async fn restore_owner(&self) {
        let Ok(Some(record)) = self.lease.peek().await else {
            return;
        };
        let _operation = self.operation.lock().await;
        if self.follower
            || !self.local_token().is_cancelled()
            || self
                .stop_generation
                .load(std::sync::atomic::Ordering::SeqCst)
                != 0
            || lock(&self.placement).is_some()
            || lock(&self.transferring).is_some()
            || !managed::candidate_owner(&record.owner)
            || record.epoch == 0
            || record.expires_at <= chrono::Utc::now()
            || self.lease.holds().await
        {
            return;
        }
        self.gate.store(false, std::sync::atomic::Ordering::SeqCst);
        *lock(&self.local) = CancellationToken::new();
        self.show(status::Shown::resumed);
    }

    async fn run_cloud(&self, job: &PollJob) {
        let mut retry = Retry::default();
        let mut lease = LeaseRead::default();
        loop {
            let pause = {
                let _operation = self.operation.lock().await;
                self.refresh_effective(&mut lease).await;
                let link = self.link.read().await.clone();
                self.observe_cloud(job, link.as_deref(), &mut retry).await
            };
            tokio::select! {
                () = self.wake.notified() => {}
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    async fn observe_cloud(
        &self,
        job: &PollJob,
        link: Option<&RunnerLink>,
        retry: &mut Retry,
    ) -> Duration {
        if lock(&self.status).is_stopped() {
            return RETRY_AFTER;
        }
        if let Some(link) = link {
            let state = self.poll(link, job).await;
            let busy = queue_busy(&job.queue).await;
            self.note(Some(state), busy).await;
            if state != LinkState::Runner {
                self.handoff_held();
                return idle_pause(busy, &self.config).min(RETRY_AFTER);
            }
            self.show(|shown| shown.troubled(None));
            let pause = idle_pause(busy, &self.config);
            // Followers do not have a live feed. Discover work queued
            // elsewhere even if our journal was empty on the last poll.
            return if self.follower {
                pause.min(RETRY_AFTER)
            } else {
                pause
            };
        }

        if !self.follower {
            if let Err(error) = job.queue.settle_landed_runs().await {
                warn!(%error, "Could not settle the runner's landed runs; tried again next poll");
            }
        }
        let busy = queue_busy(&job.queue).await;
        self.note(None, busy).await;
        if lock(&self.status).machine().is_some() {
            self.handoff_held();
            return idle_pause(busy, &self.config).min(RETRY_AFTER);
        } else if retry.due() {
            if let Some(cloud) = cloud() {
                self.connect(&cloud, job).await;
                retry.attempted();
            } else {
                // Attaching the hub wakes us immediately. Do not spend a retry.
                retry.next = None;
                self.reconnect_failed("Waiting for the cloud connection.");
            }
        }
        retry.pause(idle_pause(busy, &self.config))
    }

    pub(super) fn handoff_held(&self) {
        self.show(|shown| {
            shown.troubled(Some(
                "Runner turnover held. Waiting for the verified owner to answer.".into(),
            ));
        });
    }
}

/// How often the lease is read from GitHub while work waits.
const LEASE_EVERY: Duration = Duration::from_secs(60);

/// The lease as last read, at most every [`LEASE_EVERY`].
#[derive(Default)]
pub(super) struct LeaseRead {
    at: Option<Instant>,
    seen: Option<LeaseSeen>,
}

impl LeaseRead {
    /// The lease, read again when the last read is older than
    /// [`LEASE_EVERY`]; `None` when it couldn't be read (logged).
    pub(super) async fn read(&mut self, lease: &RemoteLease) -> Option<LeaseSeen> {
        if self.at.is_some_and(|at| at.elapsed() < LEASE_EVERY) {
            return self.seen.clone();
        }
        self.at = Some(Instant::now());
        self.seen = match lease.seen().await {
            Ok(seen) => Some(seen),
            Err(error) => {
                tracing::debug!(%error, "Could not read the merge queue's landing lease");
                None
            }
        };
        self.seen.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn stale_or_idle_queues_retry_without_waiting_for_work_or_spinning() {
        let mut retry = Retry::default();
        assert!(retry.due());
        retry.attempted();
        assert_eq!(retry.pause(Duration::from_secs(3600)), RETRY_AFTER);
        assert_eq!(retry.pause(BUSY_POLL), BUSY_POLL);
        tokio::time::advance(RETRY_AFTER - Duration::from_secs(1)).await;
        assert!(!retry.due());
        assert_eq!(retry.pause(BUSY_POLL), Duration::from_secs(1));
        tokio::time::advance(Duration::from_secs(1)).await;
        assert!(retry.due());
    }
}
