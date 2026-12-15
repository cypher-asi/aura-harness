//! Who may call a cloud node, and which of its routes
//! (`docs/cloud-isolation.md` I5 and I6).
//!
//! # Invariants
//!
//! - Only the hub calls a cloud node, with the node token of its latest
//!   claim; no other node's token opens anything here.
//! - The token opens only its role's routes ([`NodeRole::opens`]), and
//!   nothing once the claim's time is up.

use super::CloudNode;
use aura_core_protocol::cloud::NodeRole;
use axum::http::{HeaderMap, StatusCode};
use std::sync::PoisonError;
use std::time::Instant;
use zeroize::Zeroizing;

/// Who called a cloud node: only ever its hub, with the node token. A
/// cloud node takes nothing from another node (`docs/cloud-isolation.md`
/// I5): peer mail comes through the hub, which checks who sent it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caller {
    /// The hub, with the node token.
    Hub,
}

pub(super) struct Claim {
    pub(super) node_id: String,
    pub(super) node_token: Zeroizing<String>,
    pub(super) public_url: Option<String>,
    /// The routes the node token opens; every one from a hub before roles.
    pub(super) role: Option<NodeRole>,
    /// When the node token stops opening anything; never from a hub
    /// before expiry.
    pub(super) expires_at: Option<Instant>,
}

impl CloudNode {
    /// Check a request's bearer token for `path`. Only meaningful when
    /// [`Self::enabled`]. The token opens only the routes of the claim's
    /// role, and nothing once the claim's time is up
    /// (`docs/cloud-isolation.md` I6): the hub claims again before then.
    ///
    /// # Errors
    ///
    /// `503` while unclaimed, `401` for a missing, wrong or expired token,
    /// `403` for a route the node's role doesn't open.
    pub fn authorize(&self, headers: &HeaderMap, path: &str) -> Result<Caller, StatusCode> {
        self.authorize_at(headers, path, Instant::now())
    }

    /// [`Self::authorize`] at `now`.
    pub(super) fn authorize_at(
        &self,
        headers: &HeaderMap,
        path: &str,
        now: Instant,
    ) -> Result<Caller, StatusCode> {
        let guard = self.claim.read().unwrap_or_else(PoisonError::into_inner);
        let Some(claim) = guard.as_ref() else {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        };
        if aura_auth_kit::bearer::check_bearer(headers, &claim.node_token).is_err() {
            return Err(StatusCode::UNAUTHORIZED);
        }
        if claim.expires_at.is_some_and(|at| now >= at) {
            tracing::warn!("the hub's node token is past its time; waiting for a new claim");
            return Err(StatusCode::UNAUTHORIZED);
        }
        if claim.role.is_some_and(|role| !role.opens(path)) {
            return Err(StatusCode::FORBIDDEN);
        }
        // The generic legacy, runner and build-provider grants may open
        // existing workspace routes, but never initialize a new checkout.
        if path == "/v1/workspace/seed"
            && (claim.role != Some(NodeRole::Agent)
                || claim.expires_at.is_none()
                || !claim.node_id.starts_with("aura-agent-"))
        {
            return Err(StatusCode::FORBIDDEN);
        }
        Ok(Caller::Hub)
    }
}

#[cfg(test)]
#[path = "auth_tests.rs"]
mod tests;
