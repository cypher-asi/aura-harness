//! Members held on a refused sign-in carry on once the plan's tokens
//! are renewed, without the user signing in again.
//!
//! A refused token ([`refused`]) is rechecked with the provider and
//! refreshed only when it is refused there, and the user's tokens go to
//! the cloud machines' plan secrets at once. The pauses are let go
//! ([`check`], on each recovery tick) once the user's plan links changed
//! since they paused ([`AuthManager::credential_epoch`]: any process's
//! refresh or sign-in), or the recheck found every token working (the
//! machine had sent one a refresh had already replaced), and only after
//! the machines have the tokens. Each pause's cooldown still applies, so
//! a token that stays refused costs one call per cooldown.
//!
//! [`AuthManager::credential_epoch`]: aura_auth::AuthManager::credential_epoch

use super::LoopState;
use aura_auth::Owner;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::info;

/// What the sign-in pauses wait on.
#[derive(Debug, Default)]
pub(crate) struct Renewal {
    inner: Mutex<Option<Noted>>,
}

#[derive(Debug)]
struct Noted {
    owner: Owner,
    /// The plan links' epoch when the first of the pauses began
    epoch: u64,
    /// A recheck since found every token working
    confirmed: bool,
}

impl Renewal {
    fn noted(&self) -> MutexGuard<'_, Option<Noted>> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A sign-in pause began while the plan links' epoch was `epoch`;
    /// pauses already waiting keep the epoch they noted.
    fn note(&self, owner: &Owner, epoch: u64) {
        let mut noted = self.noted();
        if noted.as_ref().is_none_or(|n| &n.owner != owner) {
            *noted = Some(Noted {
                owner: owner.clone(),
                epoch,
                confirmed: false,
            });
        }
    }

    /// A recheck found every plan token working.
    fn confirm(&self, owner: &Owner) {
        if let Some(n) = self.noted().as_mut().filter(|n| &n.owner == owner) {
            n.confirmed = true;
        }
    }

    /// No pause waits any more.
    pub(crate) fn forget(&self) {
        *self.noted() = None;
    }

    /// Whether the tokens the pauses wait on were renewed, the epoch
    /// being `epoch` now. When so, what was noted is forgotten.
    fn take_renewed(&self, owner: &Owner, epoch: u64) -> bool {
        let mut noted = self.noted();
        let renewed = noted
            .as_ref()
            .is_some_and(|n| &n.owner == owner && (n.confirmed || n.epoch != epoch));
        if renewed {
            *noted = None;
        }
        renewed
    }
}

/// A model refused the user's sign-in and an agent pauses for it. When
/// it refused the access token itself (`token_refused`), find which,
/// have it refreshed and pass the tokens to the cloud machines, off the
/// loop.
pub(super) fn refused(state: &LoopState<'_>, token_refused: bool) {
    let owner = state.auth.owner();
    let renewal = &state.hub.recovery.renewal;
    renewal.note(&owner, state.auth.credential_epoch(&owner));
    if !token_refused {
        return;
    }
    let auth = Arc::clone(&state.auth);
    let cloud = state.cloud.hub();
    let hub = Arc::downgrade(&state.hub);
    tokio::spawn(async move {
        let found = auth.recheck_access_tokens().await;
        if auth.owner() != owner {
            return;
        }
        if let Some(cloud) = cloud {
            cloud.sync_plans(&owner).await;
        }
        if found.all_working() {
            if let Some(hub) = hub.upgrade() {
                hub.recovery.renewal.confirm(&owner);
            }
        }
    });
}

/// Let the sign-in pauses go once the tokens they wait on are renewed,
/// after the cloud machines have them.
pub(super) async fn check(state: &LoopState<'_>) {
    let recovery = &state.hub.recovery;
    if recovery.waiting_for_sign_in().is_empty() {
        recovery.renewal.forget();
        return;
    }
    let owner = state.auth.owner();
    if !recovery
        .renewal
        .take_renewed(&owner, state.auth.credential_epoch(&owner))
    {
        return;
    }
    if let Some(cloud) = state.cloud.hub() {
        cloud.sync_plans(&owner).await;
    }
    info!("The plan sign-in was renewed; the agents paused on it carry on");
    recovery.credentials_renewed();
}

#[cfg(test)]
mod tests {
    use super::{Owner, Renewal};

    #[test]
    fn switching_profiles_is_not_a_renewal() {
        let renewal = Renewal::default();
        let zid = Owner::Zid {
            user_id: "a".into(),
        };
        renewal.note(&zid, 1);
        assert!(!renewal.take_renewed(&Owner::Local, 2));
        renewal.note(&Owner::Local, 2);
        renewal.confirm(&zid);
        assert!(!renewal.take_renewed(&Owner::Local, 2));
    }

    #[test]
    fn pauses_wait_until_the_epoch_moves_or_a_recheck_confirms() {
        let renewal = Renewal::default();
        let owner = Owner::Local;
        assert!(!renewal.take_renewed(&owner, 1), "nothing noted");
        renewal.note(&owner, 1);
        renewal.note(&owner, 2);
        assert!(
            !renewal.take_renewed(&owner, 1),
            "the first pause's epoch stands"
        );
        assert!(renewal.take_renewed(&owner, 2));
        assert!(!renewal.take_renewed(&owner, 3), "taken once");

        renewal.note(&owner, 3);
        renewal.confirm(&owner);
        assert!(
            renewal.take_renewed(&owner, 3),
            "a recheck found them working"
        );

        renewal.note(&owner, 4);
        renewal.forget();
        renewal.note(&owner, 5);
        assert!(
            !renewal.take_renewed(&owner, 5),
            "a forgotten note starts over"
        );
    }
}
