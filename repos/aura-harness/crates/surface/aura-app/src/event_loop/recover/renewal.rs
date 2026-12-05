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
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tracing::info;

/// What the sign-in pauses wait on.
#[derive(Debug, Default)]
pub(crate) struct Renewal {
    inner: Mutex<Noted>,
}

#[derive(Debug, Default)]
struct Noted {
    /// The plan links' epoch when the first of the pauses began
    epoch: Option<u64>,
    /// A recheck since found every token working
    confirmed: bool,
}

impl Renewal {
    fn noted(&self) -> MutexGuard<'_, Noted> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A sign-in pause began while the plan links' epoch was `epoch`;
    /// pauses already waiting keep the epoch they noted.
    pub(crate) fn note(&self, epoch: u64) {
        self.noted().epoch.get_or_insert(epoch);
    }

    /// A recheck found every plan token working.
    pub(crate) fn confirm(&self) {
        self.noted().confirmed = true;
    }

    /// No pause waits any more.
    pub(crate) fn forget(&self) {
        *self.noted() = Noted::default();
    }

    /// Whether the tokens the pauses wait on were renewed, the epoch
    /// being `epoch` now. When so, what was noted is forgotten.
    pub(crate) fn take_renewed(&self, epoch: u64) -> bool {
        let mut noted = self.noted();
        let renewed = noted.confirmed || noted.epoch.is_some_and(|then| then != epoch);
        if renewed {
            *noted = Noted::default();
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
    renewal.note(state.auth.credential_epoch(&owner));
    if !token_refused {
        return;
    }
    let auth = Arc::clone(&state.auth);
    let cloud = state.cloud.hub();
    let hub = Arc::downgrade(&state.hub);
    tokio::spawn(async move {
        let found = auth.recheck_access_tokens().await;
        if let Some(cloud) = cloud {
            cloud.sync_plans(&owner).await;
        }
        if found.all_working() {
            if let Some(hub) = hub.upgrade() {
                hub.recovery.renewal.confirm();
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
        .take_renewed(state.auth.credential_epoch(&owner))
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
    use super::Renewal;

    #[test]
    fn pauses_wait_until_the_epoch_moves_or_a_recheck_confirms() {
        let renewal = Renewal::default();
        assert!(!renewal.take_renewed(1), "nothing noted");
        renewal.note(1);
        renewal.note(2);
        assert!(!renewal.take_renewed(1), "the first pause's epoch stands");
        assert!(renewal.take_renewed(2));
        assert!(!renewal.take_renewed(3), "taken once");

        renewal.note(3);
        renewal.confirm();
        assert!(renewal.take_renewed(3), "a recheck found them working");

        renewal.note(4);
        renewal.forget();
        renewal.note(5);
        assert!(!renewal.take_renewed(5), "a forgotten note starts over");
    }
}
