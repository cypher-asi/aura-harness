//! `POST /v1/hub/gateway-token`: a token a hub's member machine calls the
//! model gateway with, instead of the user's zID token
//! (`docs/cloud-isolation.md` I7, decision D8).
//!
//! The hub asks for one per agent turn with its hub token (scope
//! `hub:gateway`). The token is an EdDSA JWT signed with aura-api's
//! hub-token key, published at `/.well-known/jwks.json`: `aud` is the
//! gateway ([`GATEWAY_AUDIENCE`]) and nothing else, `sub` the user, `agent`
//! the agent it is for, and it lasts [`GATEWAY_TOKEN_SECS`]. aura-api
//! itself takes it nowhere: no route here accepts that audience.

use super::hub::HubError;
use crate::hub_auth::{scopes, HubAuthError, HubCaller};
use crate::state::AppState;
use aura_db::Uuid;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::json;

/// The audience gateway tokens name: the model gateway.
pub const GATEWAY_AUDIENCE: &str = "aura-gateway";

/// How long a gateway token lasts.
pub const GATEWAY_TOKEN_SECS: u64 = 15 * 60;

/// Longest agent id taken.
const MAX_AGENT_LEN: usize = 128;

/// A gateway token's claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GatewayClaims {
    pub iss: String,
    pub aud: String,
    /// The user, a zID identity id: whom the gateway bills.
    pub sub: String,
    /// The agent whose turn it is for.
    pub agent: String,
    /// The hub that asked.
    pub hub_id: Uuid,
    pub iat: u64,
    pub exp: u64,
    pub jti: String,
}

#[derive(Deserialize)]
struct Ask {
    agent_id: String,
}

/// A gateway token for one of the hub's agents.
pub(super) async fn gateway_token(
    State(state): State<AppState>,
    hub: HubCaller,
    body: Bytes,
) -> Result<Response, HubError> {
    hub.require(scopes::GATEWAY)?;
    let signer = state
        .hub_auth
        .signer
        .as_ref()
        .ok_or(HubAuthError::Unavailable)?;
    let Ask { agent_id } =
        serde_json::from_slice(&body).map_err(|e| HubError::Invalid(format!("the body: {e}")))?;
    if !plain_agent(&agent_id) {
        return Err(HubError::Invalid(
            "agent_id is empty, too long or not plain".to_string(),
        ));
    }
    let now = aura_zauth::unix_now();
    let claims = GatewayClaims {
        iss: state.hub_auth.origin.clone(),
        aud: GATEWAY_AUDIENCE.to_string(),
        sub: hub.claims.sub.clone(),
        agent: agent_id,
        hub_id: hub.hub_id,
        iat: now,
        exp: now + GATEWAY_TOKEN_SECS,
        jti: Uuid::now_v7().to_string(),
    };
    let token = signer
        .sign_with_typ("JWT", &claims)
        .map_err(HubAuthError::from)?;
    tracing::debug!(hub_id = %hub.hub_id, agent = %claims.agent, "gateway token issued");
    let body = json!({ "token": token, "expires_in": GATEWAY_TOKEN_SECS });
    Ok(([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response())
}

/// Whether `agent` is 1 to [`MAX_AGENT_LEN`] letters, digits and `-_`.
fn plain_agent(agent: &str) -> bool {
    !agent.is_empty()
        && agent.len() <= MAX_AGENT_LEN
        && agent
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_agent_ids_are_taken() {
        assert!(plain_agent("0a1b2c"));
        assert!(!plain_agent(""));
        assert!(!plain_agent("a b"));
        assert!(!plain_agent(&"a".repeat(MAX_AGENT_LEN + 1)));
    }
}
