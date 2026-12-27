//! One journal format for controllers, runners and cloud followers.

use super::*;

impl MergeQueue {
    /// Open `repo`'s queue. Nothing is recovered or changed until a
    /// [`Processor`] takes it.
    ///
    /// # Errors
    /// The queue file can't be read.
    pub async fn open(
        repo: RepoPaths,
        integrator: Arc<dyn Integrator>,
        limits: Limits,
    ) -> Result<Self, QueueError> {
        Self::load(repo, integrator, limits, false).await
    }

    /// Open a cloud hub's journal. Only the managed runner may look up
    /// commit metadata on GitHub or start a processor. The hub still
    /// records pushes before transmission and mirrors the runner's pages.
    ///
    /// # Errors
    /// The queue file can't be read.
    pub async fn open_follower(
        repo: RepoPaths,
        integrator: Arc<dyn Integrator>,
        limits: Limits,
    ) -> Result<Self, QueueError> {
        Self::load(repo, integrator, limits, true).await
    }

    async fn load(
        repo: RepoPaths,
        integrator: Arc<dyn Integrator>,
        limits: Limits,
        follower: bool,
    ) -> Result<Self, QueueError> {
        let store = QueueStore::new(repo.queue_dir());
        let loading = store.clone();
        let (state, _) = blocking(move || loading.load()).await?;
        let (events, _) = broadcast::channel(256);
        let feed = integrator.feed().unwrap_or_default();
        let inner = Inner {
            follower,
            repo,
            store,
            seen: Mutex::new(state),
            wake: Notify::new(),
            lease_freed: Notify::new(),
            events,
            integrator,
            limits,
            mirrored_hold: std::sync::Mutex::new(None),
            feed,
            landed: std::sync::Mutex::default(),
            drain: std::sync::Mutex::default(),
            renewals: watchdog::Watch::default(),
            charge: std::sync::Mutex::default(),
            mirrored_run: std::sync::Mutex::default(),
            recording: std::sync::atomic::AtomicBool::new(false),
            claims: claims::Claims::default(),
        };
        Ok(Self {
            inner: Arc::new(inner),
        })
    }
}
