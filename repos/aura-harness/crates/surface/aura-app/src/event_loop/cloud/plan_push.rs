//! Every new plan token reaches the cloud machines at once.
//!
//! A refresh revokes the access token it replaces, and boxd keeps giving
//! that one to every machine until the hub rewrites the plan secret.
//! Waiting for the hub's periodic sync would leave every busy machine's
//! calls refused meanwhile, each held member asking for yet another
//! refresh. So each token this app keeps ([`AuthManager::renewals`]: a
//! refresh or a sign-in) is pushed to the machines as soon as it is kept.

use std::future::Future;
use std::sync::Arc;

use aura_auth::AuthManager;
use futures_util::future::BoxFuture;
use tokio::sync::watch;

use super::LoopState;
use crate::cloud::CloudHub;

/// Give a new `hub` the users' plan credentials, and push `auth`'s
/// user's tokens to their machines whenever it keeps new ones, for as
/// long as the hub runs.
pub(super) fn attach(auth: &Arc<AuthManager>, hub: &Arc<CloudHub>) {
    hub.set_plan_credentials(Arc::new(crate::cloud::plans::VaultPlans(Arc::clone(auth))));
    let weak = Arc::downgrade(hub);
    let owner_of = Arc::clone(auth);
    let push = move || -> Option<BoxFuture<'static, ()>> {
        let hub = weak.upgrade()?;
        let owner = owner_of.owner();
        Some(Box::pin(async move { hub.sync_plans(&owner).await }))
    };
    tokio::spawn(follow(auth.renewals(), push));
}

/// Run `push` after each change of `renewals`, until it says the hub is
/// gone (`None`) or nothing can change them any more.
async fn follow<F>(mut renewals: watch::Receiver<u64>, mut push: impl FnMut() -> Option<F>)
where
    F: Future<Output = ()>,
{
    while renewals.changed().await.is_ok() {
        let Some(pushed) = push() else {
            return;
        };
        pushed.await;
    }
}

/// The user signed in here or their plans changed: local agents act as
/// them, and their plan tokens go to their machines now.
pub(in crate::event_loop) fn on_auth_change(state: &LoopState<'_>) {
    let Some(hub) = state.cloud.hub() else {
        return;
    };
    let owner = state.auth.owner();
    let changed = hub.current_owner() != owner;
    hub.set_current_owner(owner.clone());
    if changed {
        tracing::info!(
            pid = std::process::id(),
            zid_owner = matches!(owner, aura_core_auth::Owner::Zid { .. }),
            "zid_startup owner_changed"
        );
    }
    tokio::spawn(async move { hub.sync_plans(&owner).await });
}

#[cfg(test)]
mod tests {
    use super::follow;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use tokio::sync::watch;

    #[tokio::test]
    async fn each_renewal_is_pushed_until_the_hub_is_gone() {
        let (renew, renewals) = watch::channel(0_u64);
        let pushes = Arc::new(AtomicUsize::new(0));
        let (pushed, mut heard) = tokio::sync::mpsc::unbounded_channel();
        let counted = Arc::clone(&pushes);
        let task = tokio::spawn(follow(renewals, move || {
            // The hub goes after its second push.
            let n = counted.fetch_add(1, Ordering::SeqCst) + 1;
            let pushed = pushed.clone();
            (n <= 2).then_some(async move {
                pushed.send(n).unwrap();
            })
        }));
        renew.send_modify(|n| *n += 1);
        assert_eq!(heard.recv().await, Some(1));
        renew.send_modify(|n| *n += 1);
        assert_eq!(heard.recv().await, Some(2));
        renew.send_modify(|n| *n += 1);
        task.await.unwrap();
        assert_eq!(pushes.load(Ordering::SeqCst), 3, "the third found no hub");
        assert!(heard.recv().await.is_none(), "and pushed nothing");
    }
}
