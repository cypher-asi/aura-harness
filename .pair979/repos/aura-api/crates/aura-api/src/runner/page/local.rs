//! Disposable single-slot authority. Not an adapter for live runner HTTP.
//! All writers must use `change`, including the simulated Git authority.
//! The reader has no route back to the controller or a mutable peer address.
use super::{DateTime, Fence, Incarnation, Records, Source, Utc, Value};
use crate::cloud_hubs::Clock;
use std::sync::{Arc, Weak};
use tokio::sync::{Mutex, MutexGuard};

/// One local start. Never forward, detach work or resolve another endpoint.
#[async_trait::async_trait]
pub trait Endpoint: Send + Sync {
    /// Abort on cancellation or at the trusted deadline.
    async fn page(&self, finished: usize, deadline: DateTime<Utc>) -> Option<Value>;
}

/// Registered independently by the supervisor, never derived from page data.
pub struct Registration(Incarnation, Weak<dyn Endpoint>);

/// Register a fresh allocation even when every visible process label repeats.
pub fn start(
    identity: Incarnation,
    endpoint: impl Endpoint + 'static,
) -> (Registration, Arc<dyn Endpoint>) {
    let peer: Arc<dyn Endpoint> = Arc::new(endpoint);
    (Registration(identity, Arc::downgrade(&peer)), peer)
}

/// Disposable supervisor state, including the independently connected peer.
pub struct State {
    pub records: Records,
    pub registration: Registration,
    pub peer: Arc<dyn Endpoint>,
}

struct Slot {
    state: State,
    revision: u64,
}

/// Sole writer. Dropping and rebuilding the slot requires a fresh relay.
pub struct Controller(Arc<Mutex<Slot>>);

/// Read-only source for a local page authority.
pub struct Reader(Arc<Mutex<Slot>>, Clock);

impl Controller {
    /// Use the relay's trusted non-regressing clock.
    pub fn open(mut state: State, clock: Clock) -> (Self, Reader) {
        state.records.revision = 1;
        let slot = Arc::new(Mutex::new(Slot { state, revision: 1 }));
        (Self(slot.clone()), Reader(slot, clock))
    }

    /// Invalidate grants before mutation. A panic or counter exhaustion leaves
    /// the slot closed rather than authorizing a partial update.
    pub async fn change(&self, update: impl FnOnce(&mut State)) -> Option<()> {
        let mut slot = self.0.lock().await;
        let next = slot
            .revision
            .checked_add(1)
            .filter(|_| slot.revision != 0)?;
        slot.revision = 0;
        update(&mut slot.state);
        slot.state.records.revision = next;
        slot.revision = next;
        Some(())
    }
}

struct Locked<'a>(MutexGuard<'a, Slot>, &'a Clock);

#[async_trait::async_trait]
impl Source for Reader {
    async fn acquire(&self, slot: &str) -> Option<Box<dyn Fence + '_>> {
        let guard = self.0.try_lock().ok()?;
        let state = &guard.state;
        let [process] = state.records.processes.as_slice() else {
            return None;
        };
        if guard.revision == 0
            || process.queue.name != slot
            || process.peer != state.registration.0
            || !state.registration.1.ptr_eq(&Arc::downgrade(&state.peer))
        {
            return None;
        }
        Some(Box::new(Locked(guard, &self.1)))
    }
}

#[async_trait::async_trait]
impl Fence for Locked<'_> {
    fn records(&self) -> Option<&Records> {
        Some(&self.0.state.records)
    }
    fn now(&self) -> Option<DateTime<Utc>> {
        DateTime::from_timestamp_millis((self.1)())
    }
    async fn page(&mut self, finished: usize, deadline: DateTime<Utc>) -> Option<Value> {
        self.0.state.peer.page(finished, deadline).await
    }
}
