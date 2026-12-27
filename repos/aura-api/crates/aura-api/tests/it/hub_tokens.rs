//! Hub grants and hub tokens: a device grants its hub's key, the hub
//! exchanges an assertion for a DPoP-bound token, and the token opens only
//! the hub's own routes while the grant lives.

mod orchestration;

use crate::support::{
    app_with_hubs, token_for, FakeAccounts, HubParts, StubZauth, HUB_ORIGIN, USER,
};
use aura_api::hub_auth::{sha256_b64, Jwk, MemoryHubGrants};
use axum::body::Body;
use axum::http::{header, Request, StatusCode};
use axum::Router;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tower::ServiceExt;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn jwt(key: &SigningKey, header: &Value, claims: &Value) -> String {
    let signed = format!(
        "{}.{}",
        URL_SAFE_NO_PAD.encode(header.to_string()),
        URL_SAFE_NO_PAD.encode(claims.to_string())
    );
    let signature = key.sign(signed.as_bytes());
    format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
}

/// What a hub does with its own key.
struct Hub {
    key: SigningKey,
    hub_id: Value,
    next: AtomicU64,
}

impl Hub {
    fn new(seed: u8, hub_id: Value) -> Self {
        Self {
            key: SigningKey::from_bytes(&[seed; 32]),
            hub_id,
            next: AtomicU64::new(0),
        }
    }

    fn jwk(&self) -> Jwk {
        Jwk::of(&self.key.verifying_key())
    }

    fn jti(&self) -> String {
        format!("jti-{}", self.next.fetch_add(1, Ordering::SeqCst))
    }

    fn assertion(&self, sub: &str) -> String {
        let claims = json!({
            "iss": self.hub_id, "sub": sub, "aud": format!("{HUB_ORIGIN}/v1/hub/token"),
            "jti": self.jti(), "iat": now(), "exp": now() + 60,
        });
        jwt(&self.key, &json!({ "alg": "EdDSA", "typ": "JWT" }), &claims)
    }

    fn proof(&self, method: &str, path: &str, token: &str) -> String {
        let header = json!({ "typ": "dpop+jwt", "alg": "EdDSA", "jwk": self.jwk() });
        let claims = json!({
            "htm": method, "htu": format!("{HUB_ORIGIN}{path}"), "iat": now(),
            "jti": self.jti(), "ath": sha256_b64(token),
        });
        jwt(&self.key, &header, &claims)
    }
}

/// `method uri` with `headers` and a JSON `body`; the status and body.
async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    headers: &[(&str, String)],
    body: &Value,
) -> (StatusCode, Value) {
    let mut request = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    for (name, value) in headers {
        request = request.header(*name, value);
    }
    let body = if body.is_null() {
        Body::empty()
    } else {
        Body::from(body.to_string())
    };
    let response = app
        .clone()
        .oneshot(request.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

fn bearer(token: &str) -> Vec<(&'static str, String)> {
    vec![("authorization", format!("Bearer {token}"))]
}

/// A hub token sent the DPoP way, with a fresh proof for `method path`.
fn dpop(hub: &Hub, token: &str, method: &str, path: &str) -> Vec<(&'static str, String)> {
    vec![
        ("authorization", format!("DPoP {token}")),
        ("dpop", hub.proof(method, path, token)),
    ]
}

struct World {
    app: Router,
    grants: Arc<MemoryHubGrants>,
    fresh: String,
}

async fn world(signs: bool) -> World {
    let zauth = StubZauth::start().await;
    let parts = HubParts {
        grants: Arc::default(),
        signs,
        origin: None,
        cloud: None,
        github: None,
    };
    let app = app_with_hubs(
        zauth.identity(),
        Arc::new(FakeAccounts::default()),
        None,
        aura_api::uploads::FILE_LIMIT,
        &parts,
    );
    World {
        app,
        grants: parts.grants,
        fresh: token_for(USER, "s1", 0),
    }
}

/// Register an activating cloud hub and grant `seed`'s key to it.
async fn granted(world: &World, seed: u8) -> Hub {
    let registration = json!({
        "kind": "cloud", "state": "activating", "machine": "aura-hub-1",
        "domain": "aura-hub-1.boxd.sh", "wire_version": 1,
    });
    let (status, made) = send(
        &world.app,
        "POST",
        "/v1/hub",
        &bearer(&world.fresh),
        &registration,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{made}");
    let hub = Hub::new(seed, made["hub"]["hub_id"].clone());
    let grant = json!({ "hub_id": hub.hub_id, "public_key": hub.jwk() });
    let (status, body) = send(
        &world.app,
        "POST",
        "/v1/hub/grants",
        &bearer(&world.fresh),
        &grant,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["grant"]["jkt"], hub.jwk().thumbprint().unwrap());
    hub
}

async fn exchange(world: &World, assertion: String) -> (StatusCode, Value) {
    let body = json!({ "assertion": assertion });
    send(&world.app, "POST", "/v1/hub/token", &[], &body).await
}

async fn hub_token(world: &World, hub: &Hub) -> String {
    let (status, body) = exchange(world, hub.assertion(USER)).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["token_type"], "DPoP");
    assert_eq!(body["expires_in"], 900);
    body["access_token"].as_str().unwrap().to_string()
}

async fn beat(world: &World, hub: &Hub, headers: &[(&str, String)]) -> (StatusCode, Value) {
    let body = json!({ "hub_id": hub.hub_id, "state": "active" });
    send(&world.app, "POST", "/v1/hub/heartbeat", headers, &body).await
}

#[tokio::test]
async fn a_granted_hub_beats_with_its_token_and_marks_itself_active() {
    let world = world(true).await;
    let hub = granted(&world, 3).await;
    let token = hub_token(&world, &hub).await;
    let headers = dpop(&hub, &token, "POST", "/v1/hub/heartbeat");
    assert_eq!(beat(&world, &hub, &headers).await.0, StatusCode::NO_CONTENT);
    let (_, found) = send(
        &world.app,
        "GET",
        "/v1/hub",
        &bearer(&world.fresh),
        &Value::Null,
    )
    .await;
    assert_eq!(found["hub"]["state"], "active");

    let (status, _) = beat(&world, &hub, &headers).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a proof is spent once");
    let events: Vec<String> = world.grants.events().into_iter().map(|e| e.event).collect();
    assert_eq!(events, ["grant.created", "token.issued"]);
}

#[tokio::test]
async fn a_hub_token_is_useless_without_the_hubs_key_or_off_its_routes() {
    let world = world(true).await;
    let hub = granted(&world, 3).await;
    let token = hub_token(&world, &hub).await;
    let thief = Hub::new(9, hub.hub_id.clone());
    let stolen = dpop(&thief, &token, "POST", "/v1/hub/heartbeat");
    assert_eq!(
        beat(&world, &hub, &stolen).await.0,
        StatusCode::UNAUTHORIZED
    );
    let wrong_route = dpop(&hub, &token, "POST", "/v1/hub");
    assert_eq!(
        beat(&world, &hub, &wrong_route).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        beat(&world, &hub, &bearer(&token)).await.0,
        StatusCode::UNAUTHORIZED,
        "as a bearer token it is no ZID sign-in"
    );
    for (method, path) in [
        ("GET", "/v1/notes/libraries"),
        ("GET", "/v1/devices"),
        ("GET", "/v1/hub"),
        ("POST", "/v1/sign-in"),
        ("DELETE", "/v1/hub"),
    ] {
        let headers = dpop(&hub, &token, method, path);
        let (status, _) = send(&world.app, method, path, &headers, &Value::Null).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{method} {path}");
    }
    let regrant = json!({ "hub_id": hub.hub_id, "public_key": thief.jwk() });
    let headers = dpop(&hub, &token, "POST", "/v1/hub/grants");
    let (status, _) = send(&world.app, "POST", "/v1/hub/grants", &headers, &regrant).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "a hub can't grant");
}

#[tokio::test]
async fn a_revoked_grant_stops_the_hub_at_once_here() {
    let world = world(true).await;
    let hub = granted(&world, 3).await;
    let token = hub_token(&world, &hub).await;
    let headers = dpop(&hub, &token, "POST", "/v1/hub/heartbeat");
    assert_eq!(beat(&world, &hub, &headers).await.0, StatusCode::NO_CONTENT);
    let old_device = token_for(USER, "s2", 3600);
    let path = format!("/v1/hub/grants/{}", hub.hub_id.as_str().unwrap());
    let (status, _) = send(
        &world.app,
        "DELETE",
        &path,
        &bearer(&old_device),
        &Value::Null,
    )
    .await;
    assert_eq!(
        status,
        StatusCode::NO_CONTENT,
        "any sign-in of the user revokes"
    );
    let headers = dpop(&hub, &token, "POST", "/v1/hub/heartbeat");
    let (status, body) = beat(&world, &hub, &headers).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "HUB_GRANT_NOT_LIVE");
    let (status, _) = exchange(&world, hub.assertion(USER)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    let (_, grant) = send(
        &world.app,
        "GET",
        &path,
        &bearer(&world.fresh),
        &Value::Null,
    )
    .await;
    assert!(grant["grant"]["revoked_at_ms"].is_i64(), "{grant}");
}

#[tokio::test]
async fn a_grant_needs_a_fresh_sign_in_and_the_users_own_hub() {
    let world = world(true).await;
    let hub = granted(&world, 3).await;
    let grant = json!({ "hub_id": hub.hub_id, "public_key": hub.jwk() });
    let stale = token_for(USER, "s1", 11 * 60);
    let (status, body) = send(
        &world.app,
        "POST",
        "/v1/hub/grants",
        &bearer(&stale),
        &grant,
    )
    .await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert_eq!(body["error"]["code"], "FRESH_SIGN_IN_REQUIRED");
    let other = token_for(crate::support::OTHER_USER, "o1", 0);
    let (status, _) = send(
        &world.app,
        "POST",
        "/v1/hub/grants",
        &bearer(&other),
        &grant,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "another user's hub");
    let bad_key =
        json!({ "hub_id": hub.hub_id, "public_key": { "kty": "RSA", "crv": "x", "x": "y" } });
    let (status, _) = send(
        &world.app,
        "POST",
        "/v1/hub/grants",
        &bearer(&world.fresh),
        &bad_key,
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn an_assertion_is_spent_once_and_must_be_the_granted_keys() {
    let world = world(true).await;
    let hub = granted(&world, 3).await;
    let assertion = hub.assertion(USER);
    assert_eq!(exchange(&world, assertion.clone()).await.0, StatusCode::OK);
    assert_eq!(
        exchange(&world, assertion).await.0,
        StatusCode::UNAUTHORIZED
    );
    let thief = Hub::new(9, hub.hub_id.clone());
    assert_eq!(
        exchange(&world, thief.assertion(USER)).await.0,
        StatusCode::UNAUTHORIZED
    );
    let other_user = hub.assertion(crate::support::OTHER_USER);
    assert_eq!(
        exchange(&world, other_user).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn a_grant_far_from_its_end_is_not_extended() {
    let world = world(true).await;
    let hub = granted(&world, 3).await;
    let path = format!("/v1/hub/grants/{}/extend", hub.hub_id.as_str().unwrap());
    let (status, body) = send(
        &world.app,
        "POST",
        &path,
        &bearer(&world.fresh),
        &Value::Null,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let events: Vec<String> = world.grants.events().into_iter().map(|e| e.event).collect();
    assert_eq!(events, ["grant.created"], "nothing to extend yet");
}

#[tokio::test]
async fn without_a_signing_key_exchange_is_503_and_the_key_set_is_empty() {
    let world = world(false).await;
    let hub = granted(&world, 3).await;
    let (status, body) = exchange(&world, hub.assertion(USER)).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "HUB_TOKENS_UNAVAILABLE");
    let (_, keys) = send(
        &world.app,
        "GET",
        "/.well-known/jwks.json",
        &[],
        &Value::Null,
    )
    .await;
    assert_eq!(keys["keys"], json!([]));

    let signing = world_keys().await;
    assert_eq!(signing["keys"][0]["crv"], "Ed25519");
}

async fn world_keys() -> Value {
    let world = world(true).await;
    send(
        &world.app,
        "GET",
        "/.well-known/jwks.json",
        &[],
        &Value::Null,
    )
    .await
    .1
}
