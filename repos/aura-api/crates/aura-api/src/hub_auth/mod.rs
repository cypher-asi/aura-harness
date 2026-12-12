//! Hubs as callers of aura-api (`docs/cloud-isolation.md`, section 5.1,
//! option B): a hub holds no zID session and no service key. It holds an
//! Ed25519 key pair it made itself; its user's device grants that key
//! ([`grants`]); the hub exchanges a signed assertion for a short-lived
//! hub token ([`token`]) and sends it with a DPoP proof ([`dpop`]) on
//! every request. Extract [`HubCaller`] to require a hub, [`Principal`]
//! to take a hub or a signed-in user.
//!
//! # Invariants
//!
//! - A hub token is checked against aura-api's own key, its proof against
//!   the key it is bound to, and its grant and `hubs` row against the
//!   database at most [`LIVENESS_TTL`] before: a revoked grant or a
//!   retired hub is refused within a minute, not at the token's expiry.
//! - Its tenant comes from the token aura-api signed, so row-level
//!   security applies exactly as for a user.
//! - Routes that extract [`crate::auth::Caller`] take only zID tokens:
//!   Notes, uploads, the device relay, sign-in, registering a hub and
//!   grants all refuse a hub token by construction.
//! - A proof's `jti` is refused when seen again within the proof window
//!   by the same instance; across instances, the proof's minute and its
//!   binding to one method, URL and token are the bound.

mod dpop;
pub mod grants;
mod jose;
pub mod token;

pub use dpop::{
    assertion_subject, check_assertion, check_proof, AssertionClaims, ProofTarget,
    ASSERTION_MAX_SECS, PROOF_WINDOW_SECS,
};
pub use grants::{AuditEvent, Grant, HubGrants, MemoryHubGrants, PgHubGrants};
pub use jose::{sha256_b64, thumbprint, Jwk, Refused};
pub use token::{scopes, Confirmation, HubClaims, HubSigner, HUB_TOKEN_SECS};

use crate::auth::{Caller, ZosUserId};
use crate::error::ApiError;
use crate::hubs::HubState;
use crate::state::AppState;
use aura_db::{Tenant, Uuid};
use axum::extract::FromRequestParts;
use axum::http::{header, request::Parts};
use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long a grant and `hubs` row found live are trusted.
pub const LIVENESS_TTL: Duration = Duration::from_secs(60);

/// Most proofs or hubs remembered at once.
const CAPACITY: usize = 10_000;

/// Why a hub wasn't let in.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum HubAuthError {
    /// No `Authorization: DPoP` token or no `DPoP` proof.
    #[error("send a hub token as `Authorization: DPoP` with a DPoP proof")]
    Missing,
    /// The token, proof or assertion was refused.
    #[error("the hub token or its proof was refused")]
    Refused,
    /// The grant is revoked or expired, or the hub was retired or replaced.
    #[error("the hub's grant is not live")]
    NotLive,
    /// The token lacks the route's scope.
    #[error("the hub token lacks the scope {0}")]
    Scope(&'static str),
    /// aura-api has no hub-token key (`AURA_API_HUB_SIGNING_KEY`).
    #[error("hub tokens are not configured on this server")]
    Unavailable,
}

impl From<Refused> for HubAuthError {
    fn from(refused: Refused) -> Self {
        tracing::debug!(why = refused.0, "hub token refused");
        Self::Refused
    }
}

/// What hub authentication shares across requests.
pub struct HubAuth {
    /// aura-api's key, `None` without `AURA_API_HUB_SIGNING_KEY`.
    pub signer: Option<HubSigner>,
    /// aura-api's public origin: hub tokens' `iss` and `aud`, and the
    /// origin of the URLs proofs and assertions name.
    pub origin: String,
    proofs: Mutex<HashMap<String, Instant>>,
    live: Mutex<HashMap<Uuid, Instant>>,
}

impl HubAuth {
    /// Hub authentication at `origin`, signing with `signer` if any.
    #[must_use]
    pub fn new(signer: Option<HubSigner>, origin: impl Into<String>) -> Self {
        Self {
            signer,
            origin: origin.into(),
            proofs: Mutex::default(),
            live: Mutex::default(),
        }
    }

    /// The URL of `path` on aura-api, as proofs and assertions name it.
    #[must_use]
    pub fn url(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    /// Forget that `hub_id` was found live, after its grant changed here.
    pub fn forget(&self, hub_id: Uuid) {
        lock(&self.live).remove(&hub_id);
    }

    /// Spend a proof's `jti`: refused when seen within the proof window.
    fn spend_proof(&self, jti: &str, now: Instant) -> Result<(), HubAuthError> {
        let window = Duration::from_secs(2 * PROOF_WINDOW_SECS);
        let mut proofs = lock(&self.proofs);
        if proofs
            .get(jti)
            .is_some_and(|at| now.saturating_duration_since(*at) < window)
        {
            return Err(HubAuthError::Refused);
        }
        if proofs.len() >= CAPACITY {
            proofs.retain(|_, at| now.saturating_duration_since(*at) < window);
        }
        proofs.insert(jti.to_string(), now);
        Ok(())
    }

    fn known_live(&self, hub_id: Uuid, now: Instant) -> bool {
        lock(&self.live)
            .get(&hub_id)
            .is_some_and(|at| now.saturating_duration_since(*at) < LIVENESS_TTL)
    }

    fn found_live(&self, hub_id: Uuid, now: Instant) {
        let mut live = lock(&self.live);
        if live.len() >= CAPACITY {
            live.retain(|_, at| now.saturating_duration_since(*at) < LIVENESS_TTL);
        }
        live.insert(hub_id, now);
    }
}

/// The maps hold whole entries: a panic elsewhere leaves them usable.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A hub calling with its hub token.
#[derive(Debug, Clone)]
pub struct HubCaller {
    /// Its user.
    pub user: ZosUserId,
    /// The tenant its requests run as.
    pub tenant: Tenant,
    pub hub_id: Uuid,
    /// The token's claims, scopes included.
    pub claims: HubClaims,
}

impl HubCaller {
    /// Refuse unless the token carries `scope`.
    ///
    /// # Errors
    /// [`HubAuthError::Scope`].
    pub fn require(&self, scope: &'static str) -> Result<(), HubAuthError> {
        if self.claims.has_scope(scope) {
            Ok(())
        } else {
            Err(HubAuthError::Scope(scope))
        }
    }
}

impl FromRequestParts<AppState> for HubCaller {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        let auth = &state.hub_auth;
        let signer = auth.signer.as_ref().ok_or(HubAuthError::Unavailable)?;
        let token = credential(parts, "DPoP ").ok_or(HubAuthError::Missing)?;
        let proof = header_text(parts, "dpop").ok_or(HubAuthError::Missing)?;
        let now = aura_zauth::unix_now();
        let claims = signer
            .verify(token, &auth.origin, now)
            .map_err(HubAuthError::from)?;
        let target = ProofTarget {
            method: parts.method.as_str(),
            url: &auth.url(parts.uri.path()),
            token,
            jkt: &claims.cnf.jkt,
        };
        let jti = check_proof(proof, target, now).map_err(HubAuthError::from)?;
        auth.spend_proof(&jti, Instant::now())?;
        let caller = HubCaller {
            user: ZosUserId::new(claims.sub.clone()).ok_or(HubAuthError::Refused)?,
            tenant: Tenant {
                org_id: claims.org,
                user_id: claims.uid,
            },
            hub_id: claims.hub_id,
            claims,
        };
        ensure_live(state, &caller).await?;
        Ok(caller)
    }
}

/// Refuse unless the caller's grant is live for its key and user and its
/// `hubs` row is still this hub, as found at most [`LIVENESS_TTL`] ago.
async fn ensure_live(state: &AppState, caller: &HubCaller) -> Result<(), ApiError> {
    let auth = &state.hub_auth;
    if auth.known_live(caller.hub_id, Instant::now()) {
        return Ok(());
    }
    let now_ms = crate::routes::hub::now_ms();
    let grant = state.grants.get(caller.tenant, caller.hub_id).await?;
    let grant_ok = grant.is_some_and(|grant| {
        grant.is_live(now_ms)
            && grant.jkt == caller.claims.cnf.jkt
            && grant.user == caller.claims.sub
    });
    let hub = state.hubs.get(caller.tenant).await?;
    let hub_ok = hub.is_some_and(|hub| {
        hub.hub_id == caller.hub_id && hub.registration.state != HubState::Retired
    });
    if !(grant_ok && hub_ok) {
        auth.forget(caller.hub_id);
        return Err(HubAuthError::NotLive.into());
    }
    auth.found_live(caller.hub_id, Instant::now());
    Ok(())
}

/// Who calls a route that takes both a hub and a signed-in user.
#[derive(Debug, Clone)]
pub enum Principal {
    User(Caller),
    Hub(Box<HubCaller>),
}

impl FromRequestParts<AppState> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, ApiError> {
        if credential(parts, "DPoP ").is_some() {
            HubCaller::from_request_parts(parts, state)
                .await
                .map(|hub| Self::Hub(Box::new(hub)))
        } else {
            Caller::from_request_parts(parts, state)
                .await
                .map(Self::User)
        }
    }
}

/// The request's `Authorization` credential after `scheme`, if non-empty.
fn credential<'a>(parts: &'a Parts, scheme: &str) -> Option<&'a str> {
    header_text(parts, header::AUTHORIZATION.as_str())?
        .strip_prefix(scheme)
        .map(str::trim)
        .filter(|token| !token.is_empty())
}

fn header_text<'a>(parts: &'a Parts, name: &str) -> Option<&'a str> {
    parts.headers.get(name)?.to_str().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proof_jti_is_spent_once_within_the_window() {
        let auth = HubAuth::new(None, "https://api.aura.test");
        let now = Instant::now();
        assert!(auth.spend_proof("p", now).is_ok());
        assert_eq!(auth.spend_proof("p", now), Err(HubAuthError::Refused));
        let later = now + Duration::from_secs(2 * PROOF_WINDOW_SECS);
        assert!(auth.spend_proof("p", later).is_ok());
    }

    #[test]
    fn a_live_hub_is_trusted_for_the_ttl_until_forgotten() {
        let auth = HubAuth::new(None, "https://api.aura.test");
        let hub = Uuid::from_u128(1);
        let now = Instant::now();
        assert!(!auth.known_live(hub, now));
        auth.found_live(hub, now);
        assert!(auth.known_live(hub, now + Duration::from_secs(59)));
        assert!(!auth.known_live(hub, now + LIVENESS_TTL));
        auth.forget(hub);
        assert!(!auth.known_live(hub, now));
        assert_eq!(auth.url("/v1/hub"), "https://api.aura.test/v1/hub");
    }
}
