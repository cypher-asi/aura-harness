//! The checks every `Store` must pass, written against `Arc<dyn Store>`.

mod accounts;
mod guards;
mod ledger;
mod refills;
mod webhooks;

pub use accounts::*;
pub use guards::*;
pub use ledger::*;
pub use refills::*;
pub use webhooks::*;

use std::future::Future;
use std::sync::Arc;

use z_billing_store::Store;

/// Run `task` `n` times at once, each on its own task, and collect the
/// results in spawn order.
pub async fn race<T, F, Fut>(store: &Arc<dyn Store>, n: usize, task: F) -> Vec<T>
where
    T: Send + 'static,
    F: Fn(Arc<dyn Store>, usize) -> Fut,
    Fut: Future<Output = T> + Send + 'static,
{
    let handles: Vec<_> = (0..n)
        .map(|i| tokio::spawn(task(Arc::clone(store), i)))
        .collect();
    let mut results = Vec::with_capacity(n);
    for handle in handles {
        results.push(handle.await.unwrap());
    }
    results
}
