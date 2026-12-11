//! Where a user's hub is: registered by the hub, found by any device of
//! the same zID, kept from another live hub, and invisible to everyone
//! else.

use crate::support::{app, token_for, FakeAccounts, StubZauth, GOOD_TOKEN, OTHER_TOKEN, USER};
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use serde_json::{json, Value};
use std::sync::Arc;
use tower::ServiceExt;

async fn send(
    app: &Router,
    token: &str,
    method: &str,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let body = if body.is_null() {
        Vec::new()
    } else {
        serde_json::to_vec(&body).unwrap()
    };
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn server() -> Router {
    let zauth = StubZauth::start().await;
    app(zauth.identity(), Arc::new(FakeAccounts::default()))
}

fn cloud(session: &str) -> Value {
    json!({
        "kind": "cloud", "state": "active", "machine": "aura-hub-1", "region": "fra",
        "domain": "aura-hub-1.boxd.sh", "wire_version": 1,
        "public_key": "a".repeat(64), "session_id": session,
    })
}

/// A token of [`USER`] in zID session `session`, signed in just now.
fn fresh(session: &str) -> String {
    token_for(USER, session, 0)
}

/// A token of [`USER`] in zID session `session`, signed in 11 minutes ago.
fn old(session: &str) -> String {
    token_for(USER, session, 11 * 60)
}

#[tokio::test]
async fn a_registered_hub_is_found_beats_and_retires() {
    let app = server().await;
    let s1 = fresh("s1");
    assert_eq!(
        send(&app, &s1, "GET", "/v1/hub", Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, made) = send(&app, &s1, "POST", "/v1/hub", cloud("s1")).await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let hub_id = made["hub"]["hub_id"].clone();
    let (status, found) = send(&app, GOOD_TOKEN, "GET", "/v1/hub", Value::Null).await;
    assert_eq!(status, StatusCode::OK, "any device of the user finds it");
    assert_eq!(found["hub"]["domain"], "aura-hub-1.boxd.sh");
    assert_eq!(found["hub"]["hub_id"], hub_id);
    let beat = json!({ "hub_id": hub_id, "wire_version": 2 });
    assert_eq!(
        send(&app, &old("s1"), "POST", "/v1/hub/heartbeat", beat)
            .await
            .0,
        StatusCode::NO_CONTENT,
        "a heartbeat needs no fresh sign-in"
    );
    let (_, found) = send(&app, &s1, "GET", "/v1/hub", Value::Null).await;
    assert_eq!(found["hub"]["wire_version"], 2);
    assert_eq!(
        send(&app, &s1, "DELETE", "/v1/hub", Value::Null).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        send(&app, &s1, "GET", "/v1/hub", Value::Null).await.0,
        StatusCode::NOT_FOUND
    );
    let (status, _) = send(&app, &old("s2"), "POST", "/v1/hub", cloud("s2")).await;
    assert_eq!(status, StatusCode::OK, "a retired hub is replaced");
}

#[tokio::test]
async fn the_session_kept_is_the_tokens_and_another_session_echoing_it_is_taken() {
    let app = server().await;
    let (_, made) = send(&app, &fresh("s1"), "POST", "/v1/hub", cloud("forged")).await;
    assert_eq!(
        made["hub"]["session_id"], "s1",
        "the body's session is ignored"
    );

    let (_, found) = send(&app, &fresh("s2"), "GET", "/v1/hub", Value::Null).await;
    let mut echo = cloud("s1");
    echo["session_id"] = found["hub"]["session_id"].clone();
    echo["domain"] = json!("attacker.boxd.sh");
    let (status, body) = send(&app, &fresh("s2"), "POST", "/v1/hub", echo).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(body["error"]["code"], "HUB_TAKEN");
    let (_, found) = send(&app, &fresh("s1"), "GET", "/v1/hub", Value::Null).await;
    assert_eq!(found["hub"]["domain"], "aura-hub-1.boxd.sh");

    let beat = json!({ "hub_id": found["hub"]["hub_id"] });
    let (status, _) = send(&app, &fresh("s2"), "POST", "/v1/hub/heartbeat", beat).await;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "another session can't beat for it"
    );
}

#[tokio::test]
async fn a_stale_sign_in_cant_change_or_retire_a_live_hub() {
    let app = server().await;
    send(&app, &fresh("s1"), "POST", "/v1/hub", cloud("s1")).await;
    let mut moved = cloud("s1");
    moved["domain"] = json!("elsewhere.boxd.sh");
    let (status, body) = send(&app, &old("s1"), "POST", "/v1/hub", moved.clone()).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(body["error"]["code"], "FRESH_SIGN_IN_REQUIRED");
    let (status, body) = send(&app, &old("s1"), "DELETE", "/v1/hub", Value::Null).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    assert_eq!(
        send(&app, GOOD_TOKEN, "DELETE", "/v1/hub", Value::Null)
            .await
            .0,
        StatusCode::UNAUTHORIZED,
        "a token with no sign-in time is never fresh"
    );
    let (_, found) = send(&app, &fresh("s1"), "GET", "/v1/hub", Value::Null).await;
    assert_eq!(found["hub"]["state"], "active", "still live");
    let (status, _) = send(&app, &fresh("s1"), "POST", "/v1/hub", moved).await;
    assert_eq!(status, StatusCode::OK, "a fresh sign-in of its session may");
}

#[tokio::test]
async fn another_session_cant_take_a_live_hub() {
    let app = server().await;
    send(&app, &fresh("s1"), "POST", "/v1/hub", cloud("s1")).await;
    let (status, body) = send(&app, &fresh("s2"), "POST", "/v1/hub", cloud("s2")).await;
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(body["error"]["code"], "HUB_TAKEN");
    let stale = json!({ "hub_id": "0190a0a0-0000-7000-8000-000000000000" });
    let (status, _) = send(&app, &fresh("s1"), "POST", "/v1/hub/heartbeat", stale).await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a replaced hub's heartbeat is refused"
    );
}

#[tokio::test]
async fn another_users_hub_is_not_found_and_a_malformed_one_is_refused() {
    let app = server().await;
    send(&app, &fresh("s1"), "POST", "/v1/hub", cloud("s1")).await;
    assert_eq!(
        send(&app, OTHER_TOKEN, "GET", "/v1/hub", Value::Null)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let mut bad = cloud("s1");
    bad["public_key"] = json!("not hex");
    assert_eq!(
        send(&app, OTHER_TOKEN, "POST", "/v1/hub", bad).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&app, "forged", "GET", "/v1/hub", Value::Null).await.0,
        StatusCode::UNAUTHORIZED
    );
}
