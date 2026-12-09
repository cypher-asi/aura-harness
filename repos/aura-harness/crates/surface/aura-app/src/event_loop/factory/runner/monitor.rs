//! Serialize supervisor steps and explicit switches, never the idle wait.
use super::*;

impl RunnerHook {
    /// Start the runner and poll it until `job.quit`, or until the user
    /// stops it, its [`supervisor`] taking each poll's step. One the app
    /// handed back, in this run of it or the last, is tried again later.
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
            // Local by request: only an explicit request for cloud
            // ([`Self::switch`]) starts polling the runner again.
            tokio::select! {
                () = job.quit.cancelled() => return,
                () = self.resume.notified() => {}
            }
        }
    }

    async fn run_cloud(&self, job: &PollJob) {
        let mut tried: Option<Instant> = None;
        let opened = Instant::now();
        let mut ladder = ladder::load(&self.ladder_path);
        rollback::remember_rejected(&ladder);
        let mut lease = facts::LeaseRead::default();
        self.keep_hand_back(&ladder).await;
        loop {
            let operation = self.operation.lock().await;
            self.refresh_effective(&mut lease).await;
            if lock(&self.status).is_stopped() {
                let automatic = lock(&self.status).stopped_by_app();
                if !automatic || !self.may_return(&mut ladder, &job.queue).await {
                    drop(operation);
                    tokio::select! {
                        () = job.quit.cancelled() => return,
                        () = self.wake.notified() => continue,
                        () = tokio::time::sleep(BUSY_POLL * 4) => continue,
                    }
                }
                tried = None;
            }
            let link = self.link.read().await.clone();
            let state = self.poll_and_note(link.as_deref(), job).await;
            let on_probation = ladder.probation.is_some();
            let facts = self
                .facts(state, &job.queue, &mut lease, on_probation)
                .await;
            let (action, added) = self
                .climb_mirrored(&facts, &mut ladder, link.as_deref())
                .await;
            scan_added(&added, job).await;
            let healthy = state == Some(LinkState::Runner);
            if !self.take(action, healthy, job, (&mut tried, opened)).await {
                continue;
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

    /// A queue the app handed back, in this run of it or the last, lands
    /// here until the ladder says to try the runner again.
    async fn keep_hand_back(&self, ladder: &Ladder) {
        let _operation = self.operation.lock().await;
        if !lock(&self.status).is_stopped() && ladder.handed_back(chrono::Utc::now()) {
            let why = ladder.handed_back_why.as_deref().unwrap_or(HANDED_BACK);
            info!(%why, "The merge queue was handed back to this computer before the app started; it lands here");
            self.stop_because(Some(why)).await;
        }
    }
}
