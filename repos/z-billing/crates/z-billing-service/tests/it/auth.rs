//! Authentication: user tokens, service keys and admin keys, and that no
//! test bypass exists.

use serde_json::json;
use z_billing_core::{UsageSource, UserId};
use z_billing_service::config::ServiceKeys;
use z_billing_store::Store;

use crate::common::{bearer, sign_token, TestHarness, TEST_COOKIE_SECRET, TEST_SERVICE_KEY};

/// `GET /v1/accounts/me` with `authorization`; returns the status.
async fn account_status(harness: &TestHarness, authorization: &str) -> u16 {
    harness
        .server
        .get("/v1/accounts/me")
        .add_header("authorization", authorization.to_string())
        .await
        .status_code()
        .as_u16()
}

#[tokio::test]
async fn the_old_test_token_bypass_is_gone() {
    let harness = TestHarness::new();
    let user_id = UserId::generate();
    let status = account_status(&harness, &format!("Bearer test-token:{user_id}")).await;
    assert_eq!(status, 401);
    assert!(harness.store_has_no_account(&user_id).await);
}

#[tokio::test]
async fn a_signed_token_signs_the_user_in() {
    let harness = TestHarness::new();
    let user_id = UserId::generate();
    let response = harness
        .server
        .get("/v1/accounts/me")
        .add_header("authorization", bearer(&user_id))
        .await;
    response.assert_status_ok();
    let body: serde_json::Value = response.json();
    assert_eq!(body["user_id"], user_id.to_string());
}

#[tokio::test]
async fn bad_tokens_are_refused() {
    let harness = TestHarness::new();
    let user_id = UserId::generate();
    let wrong_secret = format!("Bearer {}", sign_token(&user_id, "another-secret"));
    let not_bearer = sign_token(&user_id, TEST_COOKIE_SECRET);
    for authorization in [
        wrong_secret.as_str(),
        not_bearer.as_str(),
        "Bearer not-a-jwt",
        "Bearer ",
        "",
    ] {
        assert_eq!(
            account_status(&harness, authorization).await,
            401,
            "{authorization}"
        );
    }
    let missing = harness.server.get("/v1/accounts/me").await;
    missing.assert_status_unauthorized();
}

#[tokio::test]
async fn an_expired_token_is_refused() {
    use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
    use z_billing_service::auth::{JwtClaims, SELF_SIGNED_KID};

    let harness = TestHarness::new();
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some(SELF_SIGNED_KID.to_string());
    let claims = JwtClaims {
        id: Some(UserId::generate().to_string()),
        exp: Some(chrono::Utc::now().timestamp() - 3600),
        ..JwtClaims::default()
    };
    let key = EncodingKey::from_secret(TEST_COOKIE_SECRET.as_bytes());
    let token = encode(&header, &claims, &key).unwrap();
    assert_eq!(
        account_status(&harness, &format!("Bearer {token}")).await,
        401
    );
}

/// `POST /v1/usage/quote` with `x-api-key` (when given); returns the status.
async fn quote_status(harness: &TestHarness, key: Option<&str>) -> u16 {
    let mut request = harness.server.post("/v1/usage/quote").json(&json!({
        "metric": { "type": "api_calls", "endpoint": "/x", "count": 1 }
    }));
    if let Some(key) = key {
        request = request.add_header("x-api-key", key.to_string());
    }
    request.await.status_code().as_u16()
}

#[tokio::test]
async fn service_endpoints_need_the_service_key() {
    let harness = TestHarness::new();
    let key = harness.service_api_key.clone();
    assert_eq!(quote_status(&harness, Some(&key)).await, 200);
    assert_eq!(quote_status(&harness, Some("wrong-key")).await, 401);
    assert_eq!(
        quote_status(&harness, Some(&key[..key.len() - 1])).await,
        401
    );
    assert_eq!(quote_status(&harness, None).await, 401);
}

#[tokio::test]
async fn without_a_configured_service_key_nobody_gets_in() {
    let config = z_billing_service::ServiceConfig {
        service_api_key: None,
        ..crate::common::test_config()
    };
    let harness = TestHarness::with_config(config);
    assert_eq!(quote_status(&harness, Some("")).await, 401);
    assert_eq!(quote_status(&harness, Some("anything")).await, 401);
}

const GATEWAY_KEY: &str = "gateway-key-0123456789";
const NETWORK_KEY: &str = "network-key-0123456789";

/// A harness with a usage-only key for aura-gateway and a grants-only key
/// for aura-network, beside the shared key.
fn scoped_harness(shared_key: Option<&str>) -> TestHarness {
    let setting = format!("aura-gateway:usage={GATEWAY_KEY}, aura-network:grants={NETWORK_KEY}");
    let config = z_billing_service::ServiceConfig {
        service_api_key: shared_key.map(str::to_string),
        service_keys: ServiceKeys::parse(Some(&setting)),
        ..crate::common::test_config()
    };
    TestHarness::with_config(config)
}

/// `POST /v1/credits/signup-grant` for a new user with `key`; the status.
async fn signup_status(harness: &TestHarness, key: &str) -> u16 {
    harness
        .server
        .post("/v1/credits/signup-grant")
        .add_header("x-api-key", key.to_string())
        .json(&json!({ "user_id": UserId::generate().to_string() }))
        .await
        .status_code()
        .as_u16()
}

#[tokio::test]
async fn a_service_key_opens_only_its_scopes() {
    let harness = scoped_harness(Some(TEST_SERVICE_KEY));
    assert_eq!(quote_status(&harness, Some(GATEWAY_KEY)).await, 200);
    assert_eq!(quote_status(&harness, Some(NETWORK_KEY)).await, 403);
    assert_eq!(signup_status(&harness, NETWORK_KEY).await, 200);
    assert_eq!(signup_status(&harness, GATEWAY_KEY).await, 403);
    // The shared key still opens every service route.
    assert_eq!(quote_status(&harness, Some(TEST_SERVICE_KEY)).await, 200);
    assert_eq!(signup_status(&harness, TEST_SERVICE_KEY).await, 200);
}

#[tokio::test]
async fn service_keys_work_without_the_shared_key() {
    let harness = scoped_harness(None);
    assert_eq!(quote_status(&harness, Some(GATEWAY_KEY)).await, 200);
    assert_eq!(quote_status(&harness, Some(TEST_SERVICE_KEY)).await, 401);
    assert_eq!(quote_status(&harness, Some("")).await, 401);
}

#[tokio::test]
async fn a_service_key_acts_as_its_own_service() {
    let harness = scoped_harness(None);
    let user_id = UserId::generate();
    harness
        .store
        .create_account(&z_billing_core::Account::new(user_id))
        .await
        .unwrap();
    let funding = z_billing_core::CreditTransaction::bonus(user_id, 100, 0, "test".into());
    harness.store.add_credits(&funding).await.unwrap();
    let usage = |key: &str| {
        harness
            .server
            .post("/v1/usage")
            .add_header("x-api-key", key.to_string())
            .add_header("x-service-name", "someone-else")
            .json(&json!({
                "event_id": "evt-scoped",
                "user_id": user_id.to_string(),
                "cost_cents": 10,
                "metric": { "type": "api_calls", "endpoint": "/x", "count": 1 },
            }))
    };
    usage(NETWORK_KEY).await.assert_status_forbidden();
    usage(GATEWAY_KEY).await.assert_status_ok();
    let event = harness
        .store
        .get_usage_event("evt-scoped")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(event.source, UsageSource::Custom("aura-gateway".into()));
    assert_eq!(harness.balance(&user_id).await, 90);
}

#[tokio::test]
async fn admin_endpoints_need_the_admin_key() {
    let harness = TestHarness::new();
    let body =
        json!({ "user_id": UserId::generate().to_string(), "amount_cents": 5, "reason": "x" });
    for key in [harness.service_api_key.clone(), "wrong".to_string()] {
        harness
            .server
            .post("/v1/credits/add")
            .add_header("x-admin-key", key)
            .json(&body)
            .await
            .assert_status_unauthorized();
    }
}
