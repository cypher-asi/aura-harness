//! Work that outlives the response: billing, usage records, stored
//! messages and artifacts, and the producers behind streamed answers.
//!
//! Every handler starts such work with [`spawn`], never `tokio::spawn`
//! directly. As a server of its own nothing changes: the work runs on
//! Tokio. On Vercel the function's host may freeze an instance as soon as
//! its invocation ends, which would drop a debit half-way. There the
//! bridge (`aura-gateway-vercel`) runs each request inside [`scope`] with
//! a [`Spawner`] that hands the work to the runtime's `wait_until`, so the
//! invocation stays open until it is done.
//!
//! # Invariants
//!
//! - Work started from inside a scope is in the same scope, however deep:
//!   [`spawn`] carries the scope into the task it starts, so the debit a
//!   stream's producer starts at its end is tracked like the producer.
//! - Outside any scope [`spawn`] is `tokio::spawn`, so the server binary
//!   and the tests behave as they always have.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

/// A task handed to a [`Spawner`].
pub type Task = Pin<Box<dyn Future<Output = ()> + Send + 'static>>;

tokio::task_local! {
    static SPAWNER: Spawner;
}

/// Where background work of one request goes.
#[derive(Clone)]
pub struct Spawner(Arc<dyn Fn(Task) + Send + Sync>);

impl Spawner {
    /// A spawner that hands each task to `start`, which must run it to the
    /// end (Vercel's `wait_until`, or `tokio::spawn`).
    pub fn new(start: impl Fn(Task) + Send + Sync + 'static) -> Self {
        Self(Arc::new(start))
    }

    /// Start `future` here, inside this spawner's scope, so the work it
    /// starts in turn lands here too.
    pub fn spawn<F>(&self, future: F)
    where
        F: Future<Output = ()> + Send + 'static,
    {
        (self.0)(Box::pin(SPAWNER.scope(self.clone(), future)));
    }
}

/// Start background work: in the current request's [`scope`] when there
/// is one, else on Tokio.
pub fn spawn<F>(future: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    match SPAWNER.try_with(Spawner::clone) {
        Ok(spawner) => spawner.spawn(future),
        Err(_) => {
            tokio::spawn(future);
        }
    }
}

/// Run `future` with `spawner` taking every [`spawn`] made inside it.
pub async fn scope<F: Future>(spawner: Spawner, future: F) -> F::Output {
    SPAWNER.scope(spawner, future).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use tokio::sync::oneshot;

    /// A spawner that counts its tasks and runs them on Tokio.
    fn counting() -> (Spawner, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let spawner = Spawner::new(move |task| {
            seen.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(task);
        });
        (spawner, count)
    }

    #[tokio::test]
    async fn outside_a_scope_work_still_runs() {
        let (tx, rx) = oneshot::channel();
        spawn(async move {
            let _ = tx.send(7);
        });
        assert_eq!(rx.await.unwrap(), 7);
    }

    #[tokio::test]
    async fn inside_a_scope_work_goes_to_the_spawner() {
        let (spawner, count) = counting();
        let (tx, rx) = oneshot::channel();
        scope(spawner, async move {
            spawn(async move {
                let _ = tx.send(());
            });
        })
        .await;
        rx.await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn work_started_by_background_work_stays_in_the_scope() {
        let (spawner, count) = counting();
        let (tx, rx) = oneshot::channel();
        scope(spawner, async move {
            spawn(async move {
                spawn(async move {
                    let _ = tx.send(());
                });
            });
        })
        .await;
        rx.await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn a_spawner_used_directly_scopes_its_task() {
        let (spawner, count) = counting();
        let (tx, rx) = oneshot::channel();
        spawner.spawn(async move {
            spawn(async move {
                let _ = tx.send(());
            });
        });
        rx.await.unwrap();
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }
}
