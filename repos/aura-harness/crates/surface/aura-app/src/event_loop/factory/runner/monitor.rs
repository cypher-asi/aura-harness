//! Serialize supervisor steps and explicit switches, never the idle wait.
use super::*;

impl RunnerHook {
    /// Start the runner and poll it until `job.quit`, or until the user
    /// stops it, its [`supervisor`] taking each poll's step. The app never
    /// stops it on its own: merges wait for it, whatever its trouble.
    pub(in crate::event_loop::factory) async fn run(self: Arc<Self>, job: PollJob) {
        loop {
            let local = self.local_token();
            if !local.is_cancelled() {
                tokio::select! {
                    biased;
                    () = local.cancelled() => {}
                    () = self.run_cloud(&job) => {}
                }
            }
            // Local until an explicit switch here or a pending desktop
            // request from another session completes the fenced transfer.
            tokio::select! {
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

    async fn run_cloud(&self, job: &PollJob) {
        let mut tried: Option<Instant> = None;
        let opened = Instant::now();
        let mut ladder = ladder::load(&self.ladder_path);
        rollback::remember_rejected(&ladder);
        let mut lease = facts::LeaseRead::default();
        loop {
            let operation = self.operation.lock().await;
            self.refresh_effective(&mut lease).await;
            if lock(&self.status).is_stopped() {
                // Stopped by the user: only their request for the cloud
                // starts it again ([`Self::switch`]).
                drop(operation);
                tokio::select! {
                    () = job.quit.cancelled() => return,
                    () = self.wake.notified() => continue,
                    () = tokio::time::sleep(BUSY_POLL * 4) => continue,
                }
            }
            let link = self.link.read().await.clone();
            let state = self.poll_and_note(link.as_deref(), job).await;
            let on_probation = ladder.probation.is_some();
            let facts = self
                .facts(state, &job.queue, &mut lease, on_probation)
                .await;
            // Wait can also cause a reconnect. Never run start/resize on an
            // incumbent simply because one status poll failed.
            if state != Some(LinkState::Runner)
                && (link.is_some() || lock(&self.status).machine().is_some())
            {
                self.handoff_held();
            } else if !self.turnover_held(&facts, &ladder) {
                let (action, added) = self
                    .climb_mirrored(&facts, &mut ladder, link.as_deref())
                    .await;
                scan_added(&added, job).await;
                let healthy = state == Some(LinkState::Runner);
                self.take(action, healthy, job, (&mut tried, opened)).await;
            }
            let pause = self.pause(&job.queue).await;
            drop(operation);
            tokio::select! {
                () = job.quit.cancelled() => return,
                () = self.wake.notified() => {}
                () = tokio::time::sleep(pause) => {}
            }
        }
    }

    pub(super) fn handoff_held(&self) {
        self.show(|shown| shown.troubled(Some("Runner turnover held: retain the current runner until a successor is ready and its lease handoff is verified.".into())));
    }

    /// Preview on a copy: a deferred action must not consume a retry, persist
    /// an upgrade or drop the link. Ordinary healthy polling still proceeds.
    pub(super) fn turnover_held(&self, facts: &supervisor::Facts, ladder: &Ladder) -> bool {
        if supervisor::decide(facts, &mut ladder.clone()) == Action::Wait {
            return false;
        }
        self.handoff_held();
        true
    }

    /// Poll the runner on `link`, or settle the mirrored queue without
    /// one, and note what was found; the link's state, `None` without one.
    async fn poll_and_note(&self, link: Option<&RunnerLink>, job: &PollJob) -> Option<LinkState> {
        let state = match link {
            Some(link) => Some(self.poll(link, job).await),
            None => {
                facts::settle_mirrored(&job.queue).await;
                None
            }
        };
        self.note(state, &job.queue).await;
        state
    }
}
