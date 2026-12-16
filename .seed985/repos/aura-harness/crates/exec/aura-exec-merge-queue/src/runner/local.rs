//! Isolated, single-address-space runner admission. The supervisor owns all
//! lifecycle changes. This cannot fence an independent node or a Git writer;
//! it is deliberately not installed on the HTTP or QueueRunner paths.
use super::RunnerPage;
use std::sync::{Arc, Weak};
use tokio::sync::Mutex;

/// A local page endpoint. Dropping its future must stop the read.
#[async_trait::async_trait]
pub trait Endpoint: Send + Sync {
    /// Serve only this start's page, without forwarding or resolving a name.
    async fn page(&self, finished: usize) -> Option<RunnerPage>;
}

/// Controller receipt for one start. A weak reference prevents allocation
/// reuse without keeping a stopped endpoint alive.
pub struct Start(Weak<dyn Endpoint>);

/// One disposable runner. A drain retires the start permanently.
#[derive(Default)]
pub struct Slot(Mutex<Option<Arc<dyn Endpoint>>>);

impl Slot {
    /// Only the trusted supervisor receives the registration, never the peer.
    pub async fn start(&self, endpoint: impl Endpoint + 'static) -> Start {
        let peer: Arc<dyn Endpoint> = Arc::new(endpoint);
        let registration = Start(Arc::downgrade(&peer));
        *self.0.lock().await = Some(peer);
        registration
    }

    /// Retire only the intended start, not a replacement.
    pub async fn drain(&self, start: &Start) -> bool {
        let mut current = self.0.lock().await;
        if current.as_ref().is_some_and(|peer| start.matches(peer)) {
            *current = None;
            return true;
        }
        false
    }

    /// Reject contention. Keep exclusion through the caller's synchronous
    /// commit check; the caller also owns deadline and external fences.
    pub async fn read<T>(
        &self,
        start: &Start,
        finished: usize,
        commit: impl FnOnce(RunnerPage) -> Option<T>,
    ) -> Option<T> {
        let current = self.0.try_lock().ok()?;
        let peer = current.as_ref().filter(|peer| start.matches(peer))?;
        let page = peer.page(finished).await?;
        if page.drained {
            return None;
        }
        commit(page)
    }
}

impl Start {
    fn matches(&self, peer: &Arc<dyn Endpoint>) -> bool {
        self.0.ptr_eq(&Arc::downgrade(peer))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::Notify;

    struct Peer(Arc<Notify>);

    #[async_trait::async_trait]
    impl Endpoint for Peer {
        async fn page(&self, _: usize) -> Option<RunnerPage> {
            self.0.notified().await;
            Some(RunnerPage::default())
        }
    }

    #[tokio::test]
    async fn identical_restart_cannot_serve_an_old_pin() {
        let slot = Slot::default();
        let resume = Arc::new(Notify::new());
        let old = slot.start(Peer(resume.clone())).await;
        let new = slot.start(Peer(resume.clone())).await;
        assert!(!slot.drain(&old).await);
        resume.notify_one();
        assert!(slot.read(&old, 1, Some).await.is_none());
        assert!(slot.read(&new, 1, Some).await.is_some());
    }

    #[tokio::test]
    async fn lifecycle_waits_through_commit() {
        for restart in [false, true] {
            let slot = Slot::default();
            let resume = Arc::new(Notify::new());
            let start = slot.start(Peer(resume.clone())).await;
            let mut read = Box::pin(slot.read(&start, 1, |page| {
                assert!(slot.0.try_lock().is_err());
                Some(page)
            }));
            tokio::select! {biased; _=&mut read=>panic!(), _=std::future::ready(())=>{}}
            let mut change = Box::pin(async {
                if restart {
                    slot.start(Peer(resume.clone())).await;
                } else {
                    assert!(slot.drain(&start).await);
                }
            });
            tokio::select! {biased; _=&mut change=>panic!(), _=std::future::ready(())=>{}}
            resume.notify_one();
            assert!(read.await.is_some());
            change.await;
            resume.notify_one();
            assert!(slot.read(&start, 1, Some).await.is_none());
        }
    }
}
