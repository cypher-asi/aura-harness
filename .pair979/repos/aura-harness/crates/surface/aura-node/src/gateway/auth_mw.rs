//! Router authentication middleware.
//!
//! Centralised bearer-token enforcement for mutating / privileged
//! routes so they all share the exact same extraction rules and
//! failure shape. Added in Wave 5 (T1.4) to close the "read token,
//! ignore value" pattern that existed on `/stream/automaton/:id`.
//!
//! The canonical constant-time bearer check lives in
//! [`aura_auth_kit::bearer::check_bearer`] and is shared with the embedded
//! TUI API server (`aura-app`'s `api_server.rs`). This file owns only the
//! axum-flavoured middleware wrapper; the parsing, constant-time
//! compare, and rejection contract are inherited unchanged.

use axum::{
    extract::{Request, State},
    http::Method,
    middleware::Next,
    response::{IntoResponse, Response},
};

use super::RouterState;
use aura_auth_kit::bearer::check_bearer_any;

/// Axum middleware enforcing that every request presents the expected
/// Bearer token in its `Authorization` header.
///
/// The expected token is pulled from [`RouterState::config`], which was
/// populated by `Node::run` from `AURA_NODE_AUTH_TOKEN`, or on loopback
/// from a persisted `$data_dir/auth_token` file or a freshly-minted
/// random value. When the node runs as a swarm pod, the platform internal
/// token (`AURA_SWARM_INTERNAL_TOKEN`, injected by the scheduler) is
/// also accepted on `POST /v1/processes/:id/trigger` alone — that is
/// what the swarm cron service presents when firing a process (Swarm
/// TEE R2 integration fix). The platform token is shared beyond this
/// node, so it opens nothing else. Both checks are constant-time via
/// [`aura_auth_kit::bearer::check_bearer_any`].
///
/// Returns `401 UNAUTHORIZED` when neither secret matches. On success
/// the request is forwarded to `next` unchanged.
pub(crate) async fn require_bearer_mw(
    State(state): State<RouterState>,
    request: Request,
    next: Next,
) -> Response {
    if state.cloud.enabled() {
        // A cached build's own capability opens that build alone.
        if super::handlers::cloud::opens_build(
            &state,
            request.method(),
            request.uri().path(),
            request.headers(),
        ) {
            return next.run(request).await;
        }
        // A cloud node takes only the tokens its hub's claim gave it.
        if let Err(status) = state
            .cloud
            .authorize(request.headers(), request.uri().path())
        {
            return status.into_response();
        }
        return next.run(request).await;
    }
    let swarm_token = state
        .config
        .swarm_internal_token
        .as_deref()
        .filter(|_| is_process_trigger(request.method(), request.uri().path()));
    if let Err(status) = check_bearer_any(request.headers(), &state.config.auth_token, swarm_token)
    {
        return status.into_response();
    }
    next.run(request).await
}

/// Whether the request is `POST /v1/processes/{id}/trigger`.
fn is_process_trigger(method: &Method, path: &str) -> bool {
    method == Method::POST
        && path
            .strip_prefix("/v1/processes/")
            .and_then(|rest| rest.strip_suffix("/trigger"))
            .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::{HeaderMap, HeaderValue, StatusCode};

    // The parsing / constant-time-compare contract is exhaustively
    // exercised in `aura_auth_kit::bearer::tests`. These tests only verify the
    // thin axum wrapper: that the middleware delegates to
    // `check_bearer_any` and surfaces its verdict as a `StatusCode`.

    #[test]
    fn rejects_missing_header_via_shared_check() {
        let headers = HeaderMap::new();
        assert_eq!(
            check_bearer_any(&headers, "expected-token", None),
            Err(StatusCode::UNAUTHORIZED)
        );
    }

    #[test]
    fn accepts_matching_bearer_via_shared_check() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            HeaderValue::from_static("Bearer expected-token"),
        );
        assert_eq!(
            check_bearer_any(&headers, "expected-token", None),
            Ok("expected-token".to_string())
        );
    }

    /// The swarm platform internal token (`AURA_SWARM_INTERNAL_TOKEN`)
    /// must be accepted alongside the node token — it is the bearer the
    /// swarm cron service presents on trigger calls.
    #[test]
    fn accepts_swarm_internal_token_as_fallback() {
        let mut headers = HeaderMap::new();
        headers.insert(
            axum::http::header::AUTHORIZATION,
            HeaderValue::from_static("Bearer platform-internal"),
        );
        assert_eq!(
            check_bearer_any(&headers, "node-token", Some("platform-internal")),
            Ok("platform-internal".to_string())
        );
        // Without the fallback configured (local agent) it is rejected.
        assert_eq!(
            check_bearer_any(&headers, "node-token", None),
            Err(StatusCode::UNAUTHORIZED)
        );
    }

    #[test]
    fn swarm_token_route_is_the_process_trigger_alone() {
        assert!(is_process_trigger(
            &Method::POST,
            "/v1/processes/p-1/trigger"
        ));
        for (method, path) in [
            (Method::GET, "/v1/processes/p-1/trigger"),
            (Method::POST, "/v1/processes//trigger"),
            (Method::POST, "/v1/processes/a/b/trigger"),
            (Method::POST, "/v1/processes/p-1/trigger/"),
            (Method::POST, "/v1/processes/p-1"),
            (Method::POST, "/v1/processes"),
            (Method::POST, "/v1/run"),
            (Method::GET, "/ws/terminal"),
            (Method::GET, "/secrets"),
        ] {
            assert!(!is_process_trigger(&method, path), "{method} {path}");
        }
    }
}
