//! A queue that follows its repo's target branch as it changes, without
//! a restart ([`TargetFollower`]).
//!
//! A [`GitIntegrator`] lands on the one target its config names. The
//! follower holds one built for the target [`crate::resolve_target`]
//! gives now, and builds a new one when that changes: the project's
//! setting was edited, `origin/HEAD` was learned, or a config naming
//! another target landed. The processor asks it every turn
//! ([`crate::MergeQueue::follow_target`]).
//!
//! ## Invariants
//!
//! - A run under way keeps the integrator it started with; the next one
//!   uses the new one. Nothing is swapped in the middle of a run.
//! - The new integrator reports into the old one's feed
//!   ([`GitIntegrator::with_feed`]), the one the queue listens to.
//! - Everything else it is built with (forge, credit, lease, check
//!   variables) comes from the same closure each time.

use crate::batch::BatchOutcome;
use crate::entry::MergeEntry;
use crate::integrate::{GitIntegrator, Integrator};
use crate::lease::Ownership;
use crate::report::Hold;
use crate::state::RunOutcome;
use crate::tree::{Round, RoundOutcome};
use async_trait::async_trait;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};

/// Builds the integrator of a target.
pub type BuildIntegrator = Box<dyn Fn(&str) -> GitIntegrator + Send + Sync>;

/// An integrator that lands on the repo's target as it is now.
pub struct TargetFollower {
    /// The repo's top, where the target is resolved
    top: PathBuf,
    build: BuildIntegrator,
    feed: crate::live::Feed,
    current: RwLock<Following>,
}

/// The target followed now and its integrator.
struct Following {
    target: String,
    integrator: Arc<GitIntegrator>,
}

impl TargetFollower {
    /// A follower of the target of the repo whose top is `top`, landing
    /// through what `build` makes for each target.
    pub async fn new(
        top: PathBuf,
        build: impl Fn(&str) -> GitIntegrator + Send + Sync + 'static,
    ) -> Self {
        let target = crate::resolve_target(&top).await;
        let first = build(&target);
        let feed = first.feed().unwrap_or_default();
        Self {
            top,
            build: Box::new(build),
            feed,
            current: RwLock::new(Following {
                target,
                integrator: Arc::new(first),
            }),
        }
    }

    /// The target it lands on now.
    #[must_use]
    pub fn target(&self) -> String {
        self.read(|following| following.target.clone())
    }

    fn read<T>(&self, look: impl FnOnce(&Following) -> T) -> T {
        let current = self
            .current
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        look(&current)
    }

    /// The integrator of the target now, for one call.
    fn now(&self) -> Arc<GitIntegrator> {
        self.read(|following| Arc::clone(&following.integrator))
    }

    /// Follow `target` when it isn't the one followed; whether it was new.
    fn follow(&self, target: &str) -> bool {
        let mut current = self
            .current
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if current.target == target {
            return false;
        }
        let integrator = (self.build)(target).with_feed(self.feed.clone());
        tracing::info!(
            top = %self.top.display(),
            from = %current.target,
            to = %target,
            "The merge queue follows its new target branch"
        );
        *current = Following {
            target: target.to_string(),
            integrator: Arc::new(integrator),
        };
        true
    }
}

#[async_trait]
impl Integrator for TargetFollower {
    async fn integrate(&self, entry: &MergeEntry) -> RunOutcome {
        self.now().integrate(entry).await
    }

    async fn landed(&self, entry: &MergeEntry) -> Option<String> {
        self.now().landed(entry).await
    }

    async fn already_landed(&self, entries: &[MergeEntry]) -> Vec<crate::entry::EntryId> {
        self.now().already_landed(entries).await
    }

    async fn target_tip(&self, remote: Option<&str>) -> Option<String> {
        self.now().target_tip(remote).await
    }

    async fn batch_limit(&self) -> usize {
        self.now().batch_limit().await
    }

    async fn integrate_batch(&self, entries: &[MergeEntry]) -> BatchOutcome {
        self.now().integrate_batch(entries).await
    }

    async fn pipeline_limit(&self) -> usize {
        self.now().pipeline_limit().await
    }

    async fn integrate_pipeline(&self, entries: &[MergeEntry], segment: usize) -> BatchOutcome {
        self.now().integrate_pipeline(entries, segment).await
    }

    async fn tree_limit(&self) -> usize {
        self.now().tree_limit().await
    }

    async fn integrate_round(&self, round: &Round) -> RoundOutcome {
        self.now().integrate_round(round).await
    }

    async fn own_landing(&self) -> Ownership {
        self.now().own_landing().await
    }

    async fn push_access(&self) -> Option<Hold> {
        self.now().push_access().await
    }

    fn feed(&self) -> Option<crate::live::Feed> {
        Some(self.feed.clone())
    }

    async fn clear_stale_locks(&self) {
        self.now().clear_stale_locks().await;
    }

    fn take_facts(&self) -> crate::runs::RunFacts {
        self.now().take_facts()
    }

    async fn refresh_target(&self) -> Option<String> {
        let target = crate::resolve_target(&self.top).await;
        self.follow(&target).then_some(target)
    }
}
