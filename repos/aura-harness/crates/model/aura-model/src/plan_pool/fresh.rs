//! Keeping a pool's calls off connections that hold an old token.
//!
//! On a cloud machine the bearer a call carries is a placeholder, and a
//! proxy puts the plan token in on the way to the provider
//! ([`CredentialResolver::swapped_in_transit`]). The provider keeps its
//! connections open between calls, and a connection opened before a token
//! was renewed may go on carrying the one it replaced, which the provider
//! has revoked. So the pool opens new connections whenever the node is
//! sent its routes again ([`CredentialResolver::routes_generation`]), and
//! tries a call refused with a 401 once more on a new connection before
//! it counts as the account's refusal.
//!
//! ## Invariants
//!
//! - One more try per account and call, and only for a 401: a limit, a
//!   403 and the call's own errors are answers of the provider.
//! - A resolver holding the tokens itself (the user's computer) never
//!   tries again: there the 401 is the token's, and it is refreshed.
//!
//! [`CredentialResolver::swapped_in_transit`]: aura_core_auth::CredentialResolver::swapped_in_transit
//! [`CredentialResolver::routes_generation`]: aura_core_auth::CredentialResolver::routes_generation

use std::sync::atomic::Ordering;

use aura_core_auth::InferenceCredential;
use tracing::info;

use super::PlanPool;
use crate::credentialed::sign;
use crate::routed::fallback::Sender;
use crate::{ModelRequest, ReasonerError};

impl PlanPool {
    /// Open new connections when the resolver's routes were replaced
    /// since the last call.
    fn follow_routes(&self) {
        let now = self.resolver.routes_generation();
        if self.routes_seen.swap(now, Ordering::AcqRel) != now {
            info!(
                plan = self.plan.label(),
                "The plan routes were renewed; opening new connections"
            );
            self.inner.drop_connections();
        }
    }

    /// Send `request` signed with `credential`, on connections opened
    /// since the routes were last renewed; refused with a 401 where the
    /// token is put in on the way, once more on a new connection.
    pub(super) async fn send_fresh<T: Send>(
        &self,
        request: &ModelRequest,
        credential: InferenceCredential,
        send: Sender<T>,
    ) -> Result<T, ReasonerError> {
        self.follow_routes();
        if !self.resolver.swapped_in_transit() {
            return send(self.inner.as_ref(), sign(request.clone(), credential)).await;
        }
        let first = send(
            self.inner.as_ref(),
            sign(request.clone(), credential.clone()),
        )
        .await;
        let Err(ReasonerError::Api { status: 401, .. }) = &first else {
            return first;
        };
        info!(
            plan = self.plan.label(),
            "The sign-in was refused; trying once more on a new connection"
        );
        self.inner.drop_connections();
        send(self.inner.as_ref(), sign(request.clone(), credential)).await
    }
}
