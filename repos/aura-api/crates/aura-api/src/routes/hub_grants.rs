//! Hub grants and hub tokens (see [`crate::hub_auth`]).
//!
//! | Route | Auth | What |
//! |---|---|---|
//! | `POST /v1/hub/grants` | user, fresh sign-in | Grant the caller's hub's key: `{"hub_id","public_key":{JWK}}`. Set `agent_launch:true` only for an existing cloud key to delegate account agent VM access. |
//! | `POST /v1/hub/grants/orchestrate` | fresh device | Opt the same live cloud key into agent launch and runner follow. |
//! | `GET /v1/hub/grants/{hub_id}` | user | The grant, live or not, or 404. |
//! | `POST /v1/hub/grants/{hub_id}/extend` | user | Extend a live grant within 30 days of its end to 90 days from now, and add any scope a new grant gets that it lacks (`hub:github`). |
//! | `DELETE /v1/hub/grants/{hub_id}` | user | Revoke it (204, there or not). |
//! | `POST /v1/hub/token` | the hub's assertion | `{"assertion"}` for `{"access_token","token_type":"DPoP","expires_in","scope"}`. |
//! | `GET /.well-known/jwks.json` | none | aura-api's hub-token key. |
//!
//! Every answer but the JWKS is `Cache-Control: no-store`.

use super::hub::{now_ms, HubError};
use crate::auth::Caller;
use crate::error::ApiError;
use crate::hub_auth::grants::GRANT_MS;
use crate::hub_auth::{
    assertion_subject, check_assertion, scopes, AuditEvent, Confirmation, Grant, HubAuthError,
    HubClaims, Jwk, ASSERTION_MAX_SECS, HUB_TOKEN_SECS,
};
use crate::hubs::{HubRecord, HubState};
use crate::state::AppState;
use aura_db::{Tenant, Uuid};
use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

/// The path assertions are addressed to.
pub const TOKEN_PATH: &str = "/v1/hub/token";

#[derive(Deserialize)]
struct NewGrant {
    hub_id: Uuid,
    public_key: Jwk,
    #[serde(default)]
    agent_launch: bool,
}

/// Grant the caller's hub's key. Needs a sign-in under 10 minutes old,
/// and the hub to be the caller's, not retired.
pub(super) async fn create(
    State(state): State<AppState>,
    caller: Caller,
    body: Bytes,
) -> Result<Response, HubError> {
    issue(&state, &caller, &body, false).await
}

/// A separate endpoint so old servers fail closed instead of ignoring an
/// unknown field and replacing the grant with a default one.
pub(super) async fn orchestrate(
    State(state): State<AppState>,
    caller: Caller,
    body: Bytes,
) -> Result<Response, HubError> {
    issue(&state, &caller, &body, true).await
}

async fn issue(
    state: &AppState,
    caller: &Caller,
    body: &Bytes,
    orchestration: bool,
) -> Result<Response, HubError> {
    if !caller.is_fresh() {
        return Err(crate::hubs::Refusal::NotFresh.into());
    }
    let asked: NewGrant = parse(body)?;
    let jkt = asked
        .public_key
        .thumbprint()
        .map_err(|_| HubError::Invalid("public_key is not an Ed25519 JWK".to_string()))?;
    let tenant = state.accounts.sign_in(&caller.user).await?;
    let hub = state
        .hubs
        .get(tenant)
        .await?
        .filter(|h| h.hub_id == asked.hub_id && h.registration.state != HubState::Retired)
        .ok_or(ApiError::NotFound("no such hub of yours"))?;
    let checked = if asked.agent_launch || orchestration {
        Some(cloud_grant(state, tenant, &hub, &jkt, caller).await?)
    } else {
        None
    };
    let now = now_ms();
    let grant = Grant {
        hub_id: asked.hub_id,
        user: caller.user.to_string(),
        public_key: asked.public_key,
        jkt,
        scopes: granted_scopes(checked.as_ref(), orchestration),
        session_id: caller.session_id.clone(),
        created_at_ms: now,
        expires_at_ms: now + GRANT_MS,
        revoked_at_ms: None,
    };
    if let Some(previous) = checked {
        replace(state, tenant, &previous, &grant).await?;
    } else {
        state.grants.put(tenant, &grant).await?;
        state.hub_auth.forget(grant.hub_id);
    }
    audit(state, tenant, "grant.created", &grant, caller).await?;
    Ok(private(json!({ "grant": grant })))
}

/// Opting in cannot replace the key, resurrect a grant or delegate to a desktop.
/// Each agent request also verifies the running private machine and binding.
async fn cloud_grant(
    state: &AppState,
    tenant: Tenant,
    hub: &HubRecord,
    jkt: &str,
    caller: &Caller,
) -> Result<Grant, HubError> {
    state
        .grants
        .get(tenant, hub.hub_id)
        .await?
        .filter(|g| {
            hub.registration.kind == crate::hubs::HubKind::Cloud
                && g.hub_id == hub.hub_id
                && g.jkt == jkt
                && g.user == caller.user.as_str()
                && g.is_live(now_ms())
        })
        .ok_or_else(|| {
            HubError::Invalid(
                "Agent launches need the current cloud hub key and a live grant".into(),
            )
        })
}

fn granted_scopes(previous: Option<&Grant>, orchestration: bool) -> Vec<String> {
    let mut granted: Vec<_> = scopes::GRANTED.iter().map(ToString::to_string).collect();
    if let Some(current) = previous {
        // Preserve an existing operator-enabled coordinator reservation.
        // Opting into orchestration cannot create that permission.
        if current.scopes.iter().any(|s| s == scopes::COORDINATOR) {
            granted.push(scopes::COORDINATOR.into());
        }
        granted.push(scopes::AGENT_LAUNCH.into());
        if orchestration {
            granted.push(scopes::RUNNER_FOLLOW.into());
        }
    }
    granted
}

async fn replace(
    state: &AppState,
    tenant: Tenant,
    previous: &Grant,
    grant: &Grant,
) -> Result<(), HubError> {
    if !state.grants.replace(tenant, previous, grant).await? {
        return Err(HubError::Taken(
            "The hub grant changed. Check the current grant before retrying.".into(),
        ));
    }
    state.hub_auth.forget(grant.hub_id);
    Ok(())
}

/// The grant of one of the caller's hubs.
pub(super) async fn get(
    State(state): State<AppState>,
    caller: Caller,
    Path(hub_id): Path<Uuid>,
) -> Result<Response, HubError> {
    let (_, grant) = grant_of(&state, &caller, hub_id).await?;
    Ok(private(json!({ "grant": grant })))
}

/// Extend a live grant near its end; one further off is left as it is.
pub(super) async fn extend(
    State(state): State<AppState>,
    caller: Caller,
    Path(hub_id): Path<Uuid>,
) -> Result<Response, HubError> {
    let (tenant, mut grant) = grant_of(&state, &caller, hub_id).await?;
    let now = now_ms();
    if !grant.is_live(now) {
        return Err(HubError::Taken(
            "the grant is revoked or expired; grant the hub again".to_string(),
        ));
    }
    let previous = grant.clone();
    let widened = widen_scopes(&mut grant.scopes);
    let extended = grant.may_extend(now);
    if extended {
        grant.expires_at_ms = now + GRANT_MS;
    }
    if extended || widened {
        replace(&state, tenant, &previous, &grant).await?;
        let event = if extended {
            "grant.extended"
        } else {
            "grant.scopes_added"
        };
        audit(&state, tenant, event, &grant, &caller).await?;
    }
    Ok(private(json!({ "grant": grant })))
}

/// Add to `scopes` every scope a new grant gets that it lacks, so a hub
/// granted before a scope existed (`hub:github`) gets it when its user
/// next extends the grant; whether any was added.
fn widen_scopes(scopes: &mut Vec<String>) -> bool {
    let before = scopes.len();
    for scope in scopes::GRANTED {
        if !scopes.iter().any(|held| held == scope) {
            scopes.push((*scope).to_string());
        }
    }
    scopes.len() != before
}

/// Revoke a grant; revoking none is fine. Any sign-in of the user may.
pub(super) async fn revoke(
    State(state): State<AppState>,
    caller: Caller,
    Path(hub_id): Path<Uuid>,
) -> Result<StatusCode, HubError> {
    let tenant = state.accounts.sign_in(&caller.user).await?;
    if let Some(mut grant) = state.grants.get(tenant, hub_id).await? {
        if grant.user == caller.user.as_str() && grant.revoked_at_ms.is_none() {
            grant.revoked_at_ms = Some(now_ms());
            state.grants.put(tenant, &grant).await?;
            audit(&state, tenant, "grant.revoked", &grant, &caller).await?;
        }
    }
    state.hub_auth.forget(hub_id);
    Ok(StatusCode::NO_CONTENT)
}

async fn grant_of(
    state: &AppState,
    caller: &Caller,
    hub_id: Uuid,
) -> Result<(Tenant, Grant), HubError> {
    let tenant = state.accounts.sign_in(&caller.user).await?;
    let grant = state
        .grants
        .get(tenant, hub_id)
        .await?
        .filter(|grant| grant.user == caller.user.as_str())
        .ok_or(ApiError::NotFound("no grant for that hub"))?;
    Ok((tenant, grant))
}

async fn audit(
    state: &AppState,
    tenant: Tenant,
    event: &str,
    grant: &Grant,
    caller: &Caller,
) -> Result<(), ApiError> {
    let event = AuditEvent {
        at_ms: now_ms(),
        event: event.to_string(),
        hub_id: grant.hub_id,
        session_id: caller.session_id.clone(),
    };
    tracing::info!(event = %event.event, hub_id = %event.hub_id, "hub grant");
    Ok(state.grants.audit(tenant, &event, true).await?)
}

#[derive(Deserialize)]
struct Exchange {
    assertion: String,
}

/// Exchange a hub's signed assertion for a hub token.
pub(super) async fn token(
    State(state): State<AppState>,
    body: Bytes,
) -> Result<Response, ApiError> {
    let signer = state
        .hub_auth
        .signer
        .as_ref()
        .ok_or(HubAuthError::Unavailable)?;
    let Exchange { assertion } =
        serde_json::from_slice(&body).map_err(|_| HubAuthError::Refused)?;
    let exchanged = exchanged(&state, &assertion).await?;
    let now = aura_zauth::unix_now();
    let issued = HubClaims {
        iss: state.hub_auth.origin.clone(),
        aud: state.hub_auth.origin.clone(),
        sub: exchanged.grant.user.clone(),
        org: exchanged.tenant.org_id,
        uid: exchanged.tenant.user_id,
        hub_id: exchanged.grant.hub_id,
        scope: exchanged.grant.scopes.join(" "),
        cnf: Confirmation {
            jkt: exchanged.grant.jkt.clone(),
        },
        iat: now,
        exp: now + HUB_TOKEN_SECS,
        jti: Uuid::now_v7().to_string(),
    };
    let access_token = signer.issue(&issued).map_err(HubAuthError::from)?;
    let event = AuditEvent {
        at_ms: now_ms(),
        event: "token.issued".to_string(),
        hub_id: issued.hub_id,
        session_id: None,
    };
    state.grants.audit(exchanged.tenant, &event, false).await?;
    Ok(private(json!({
        "access_token": access_token, "token_type": "DPoP",
        "expires_in": HUB_TOKEN_SECS, "scope": issued.scope,
    })))
}

/// An assertion that passed: its tenant and the live grant it signed for.
struct Exchanged {
    tenant: Tenant,
    grant: Grant,
}

/// Check `assertion` against its hub's grant and `hubs` row, and spend
/// its `jti`.
async fn exchanged(state: &AppState, assertion: &str) -> Result<Exchanged, ApiError> {
    let (hub_id, sub) = assertion_subject(assertion).map_err(HubAuthError::from)?;
    let user = crate::auth::ZosUserId::new(sub).ok_or(HubAuthError::Refused)?;
    let tenant = state
        .accounts
        .find(&user)
        .await?
        .ok_or(HubAuthError::Refused)?;
    let now_ms = now_ms();
    let grant = state
        .grants
        .get(tenant, hub_id)
        .await?
        .filter(|grant| grant.user == user.as_str() && grant.is_live(now_ms))
        .ok_or(HubAuthError::NotLive)?;
    let key = grant.public_key.key().map_err(HubAuthError::from)?;
    let audience = state.hub_auth.url(TOKEN_PATH);
    let claims = check_assertion(assertion, &key, &audience, aura_zauth::unix_now())
        .map_err(HubAuthError::from)?;
    let hub = state.hubs.get(tenant).await?;
    if !hub.as_ref().is_some_and(|hub| may_exchange(hub, hub_id)) {
        return Err(HubAuthError::NotLive.into());
    }
    let until_ms = now_ms + i64::try_from(2 * ASSERTION_MAX_SECS * 1000).unwrap_or(i64::MAX);
    if !state
        .grants
        .spend(tenant, &claims.jti, now_ms, until_ms)
        .await?
    {
        return Err(HubAuthError::Refused.into());
    }
    Ok(Exchanged { tenant, grant })
}

/// Whether `hub` is the row a grant of `hub_id` may exchange under: the
/// same hub, activating (so it can mark itself active) or active.
fn may_exchange(hub: &HubRecord, hub_id: Uuid) -> bool {
    hub.hub_id == hub_id
        && matches!(
            hub.registration.state,
            HubState::Activating | HubState::Active
        )
}

/// aura-api's hub-token key, or an empty set without one.
pub(super) async fn jwks(State(state): State<AppState>) -> Json<Value> {
    Json(
        state
            .hub_auth
            .signer
            .as_ref()
            .map_or_else(|| json!({ "keys": [] }), |signer| signer.jwks()),
    )
}

fn parse<T: serde::de::DeserializeOwned>(body: &Bytes) -> Result<T, HubError> {
    serde_json::from_slice(body).map_err(|e| HubError::Invalid(format!("the body: {e}")))
}

fn private(body: Value) -> Response {
    ([(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_grant_gains_the_scopes_a_new_one_gets_once() {
        let mut held = vec![scopes::SELF.to_string(), scopes::RECORDS.to_string()];
        assert!(widen_scopes(&mut held));
        assert!(held.iter().any(|scope| scope == scopes::GITHUB));
        assert_eq!(held.len(), scopes::GRANTED.len());
        assert!(!widen_scopes(&mut held), "nothing more to add");
    }
}
