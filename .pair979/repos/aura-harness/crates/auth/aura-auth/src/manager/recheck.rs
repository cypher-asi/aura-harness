//! Which plan tokens a model's refusal meant.
//!
//! Claude (and ChatGPT) refreshes rotate the grant: the access token a
//! refresh replaces stops working. A 401 from a call made here names the
//! token it was sent with ([`AuthManager::reject_bearer`]), and only that
//! token is refreshed. A cloud machine's call doesn't: boxd put the token
//! in, so the hub can't tell whether the machine sent the current token or
//! one a refresh already replaced. Refreshing blindly on such a refusal
//! would replace a working token and so revoke the one every other machine
//! still holds, whose calls are refused next: a cascade that holds every
//! member at once. [`AuthManager::recheck_access_tokens`] asks the
//! provider first.
//!
//! ## Invariants
//!
//! - A token is refreshed for a refusal only when it is the token refused,
//!   the provider refuses it now, or (when the provider can't be asked) it
//!   is older than [`FRESH_FOR_SECS`].
//! - Rechecks run one at a time, and one within [`RECHECK_EVERY`] of the
//!   last reuses it only for the same owner and plan links.

use super::{AuthManager, REFRESH_MARGIN_SECS};
use aura_core_auth::{LinkedAccount, OAuthTokens, Owner};
use chrono::{DateTime, Utc};
use std::time::{Duration, Instant};
use tracing::{info, warn};

/// How long a recheck's findings stand for the refusals after it.
const RECHECK_EVERY: Duration = Duration::from_secs(60);

/// A token this new is not taken for the one a machine had refused, when
/// the provider can't be asked: the machine most likely sent the token it
/// replaced, and has the new one by its next call.
const FRESH_FOR_SECS: i64 = 10 * 60;

pub(super) struct Cached {
    owner: Owner,
    epoch: u64,
    at: Instant,
    found: Recheck,
}

/// What a recheck found of the user's plan tokens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Recheck {
    /// Tokens the provider takes, or too new to be the one refused
    pub working: usize,
    /// Refused tokens a refresh replaced
    pub renewed: usize,
    /// Refused tokens no refresh replaced: they need a sign-in, or the
    /// refresh failed for now
    pub failed: usize,
}

impl Recheck {
    /// Whether every plan token is one the provider takes now, so work
    /// held on a refused sign-in may go on.
    #[must_use]
    pub fn all_working(&self) -> bool {
        self.failed == 0 && self.working + self.renewed > 0
    }
}

impl AuthManager {
    /// The provider refused `bearer`, an access token of `link`: refresh
    /// it on its next use rather than send it again. A newer token the
    /// vault holds by then is not `bearer`, and is kept.
    pub(super) fn reject_bearer(&self, link: &LinkedAccount, bearer: &str) {
        warn!(provider = %link.provider, account = %link.label, "The provider refused an access token; it is refreshed before it is sent again");
        self.rejected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(link.id.clone(), bearer_hash(bearer));
    }

    /// Whether `tokens` hold the access token refused for `link_id`.
    pub(super) fn is_rejected(&self, link_id: &str, tokens: &OAuthTokens) -> bool {
        self.rejected
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(link_id)
            .is_some_and(|&hash| hash == bearer_hash(&tokens.access_token))
    }

    /// A model refused one of this manager's user's plan tokens without
    /// saying which (a cloud machine's call): ask the provider whether
    /// each current token still works, and refresh only those it refuses
    /// and those already refused. Returns what it found.
    pub async fn recheck_access_tokens(&self) -> Recheck {
        let mut last = self.last_recheck.lock().await;
        let owner = self.owner();
        if let Some(previous) = last.as_ref() {
            if previous.owner == owner
                && previous.at.elapsed() < RECHECK_EVERY
                && previous.epoch == self.credential_epoch(&owner)
            {
                return previous.found;
            }
        }
        let mut found = Recheck::default();
        for link in self.plan_links(&owner) {
            if link.provider.allows_several() {
                self.recheck_link(&owner, link, &mut found).await;
            }
        }
        info!(
            working = found.working,
            renewed = found.renewed,
            failed = found.failed,
            "Rechecked the plan tokens after a refused sign-in"
        );
        // A successful refresh changes the epoch itself.
        *last = Some(Cached {
            epoch: self.credential_epoch(&owner),
            owner,
            at: Instant::now(),
            found,
        });
        found
    }

    async fn recheck_link(&self, owner: &Owner, link: LinkedAccount, found: &mut Recheck) {
        let Ok(tokens) = self.stored_tokens(&link) else {
            found.failed += 1;
            return;
        };
        if !self.is_rejected(&link.id, &tokens) {
            let Ok(adapter) = self.subscription(link.provider) else {
                return;
            };
            let works = adapter.token_works(&tokens).await;
            if !refused(works, &tokens, Utc::now()) {
                found.working += 1;
                return;
            }
            self.reject_bearer(&link, &tokens.access_token);
        }
        let renewed = self
            .credential_when(owner, link.provider, &link.id, REFRESH_MARGIN_SECS, false)
            .await;
        match renewed {
            Ok(credential) if credential.bearer != tokens.access_token => found.renewed += 1,
            Ok(_) => {
                warn!(provider = %link.provider, account = %link.label, "The refused token could not be refreshed yet");
                found.failed += 1;
            }
            Err(e) => {
                warn!(provider = %link.provider, account = %link.label, error = %e, "The refused token could not be refreshed");
                found.failed += 1;
            }
        }
    }
}

/// Whether `tokens` count as refused, the provider having answered
/// `works` at `now`.
fn refused(works: Option<bool>, tokens: &OAuthTokens, now: DateTime<Utc>) -> bool {
    match works {
        Some(works) => !works,
        None => !tokens
            .issued_at
            .is_some_and(|at| (now - at).num_seconds() < FRESH_FOR_SECS),
    }
}

/// A hash of an access token, to know it again without keeping it.
fn bearer_hash(bearer: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bearer.hash(&mut hasher);
    hasher.finish()
}
