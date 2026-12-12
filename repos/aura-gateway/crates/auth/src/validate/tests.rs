use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::json;

use super::{TokenValidator, SELF_SIGNED_KID};
use crate::test_support::{
    gateway_claims, zauth_claims, JwksStub, KEY_A, KEY_B, ZAUTH_TEST_AUDIENCE, ZAUTH_TEST_ISSUER,
};
use crate::zauth::ZauthConfig;

const COOKIE_SECRET: &str = "cookie-secret";

fn validator(aura_api_origin: &str) -> TokenValidator {
    TokenValidator::new(
        "example.auth0.test".to_string(),
        "aura-gateway-tests".to_string(),
        COOKIE_SECRET.to_string(),
    )
    .with_aura_api_origin(aura_api_origin)
}

/// A validator taking aura-api tokens from `aura_api_origin` and zauth
/// tokens whose keys `zauth_url` publishes.
fn with_zauth(aura_api_origin: &str, zauth_url: &str) -> TokenValidator {
    validator(aura_api_origin).with_zauth(&ZauthConfig {
        url: zauth_url.to_string(),
        issuer: ZAUTH_TEST_ISSUER.to_string(),
        audience: ZAUTH_TEST_AUDIENCE.to_string(),
    })
}

fn self_signed(claims: &serde_json::Value) -> String {
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some(SELF_SIGNED_KID.to_string());
    encode(
        &header,
        claims,
        &EncodingKey::from_secret(COOKIE_SECRET.as_bytes()),
    )
    .expect("test token signs")
}

#[tokio::test]
async fn aura_api_gateway_tokens_are_taken() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let token = KEY_A.sign(&gateway_claims(&stub.origin));
    let claims = validator(&stub.origin)
        .validate(&token)
        .await
        .expect("gateway token taken");
    assert_eq!(claims.user_id(), Some("user-1"));
}

#[tokio::test]
async fn aura_api_tokens_for_another_audience_are_refused() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let mut claims = gateway_claims(&stub.origin);
    claims["aud"] = json!(stub.origin);
    let token = KEY_A.sign(&claims);
    assert!(validator(&stub.origin).validate(&token).await.is_err());
}

#[tokio::test]
async fn self_signed_zid_tokens_are_still_taken() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let token = self_signed(&json!({ "id": "zid-user" }));
    let claims = validator(&stub.origin)
        .validate(&token)
        .await
        .expect("self-signed token taken");
    assert_eq!(claims.user_id(), Some("zid-user"));
    assert_eq!(stub.fetches(), 0);
}

#[tokio::test]
async fn an_eddsa_token_under_the_self_signed_key_id_is_refused() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let token = KEY_A.sign_as(SELF_SIGNED_KID, &gateway_claims(&stub.origin));
    assert!(validator(&stub.origin).validate(&token).await.is_err());
}

#[tokio::test]
async fn zauth_access_tokens_are_taken_with_their_identity() {
    let aura_api = JwksStub::serve(&[&KEY_A]).await;
    let zauth = JwksStub::serve(&[&KEY_B]).await;
    let token = KEY_B.sign(&zauth_claims());
    let claims = with_zauth(&aura_api.origin, &zauth.origin)
        .validate(&token)
        .await
        .expect("zauth token taken");
    assert_eq!(
        claims.user_id(),
        Some("0190a0a0-0000-7000-8000-00000000000a")
    );
    assert_eq!(aura_api.fetches(), 0);
}

#[tokio::test]
async fn aura_api_tokens_still_pass_beside_zauth() {
    let aura_api = JwksStub::serve(&[&KEY_A]).await;
    let zauth = JwksStub::serve(&[&KEY_B]).await;
    let token = KEY_A.sign(&gateway_claims(&aura_api.origin));
    let claims = with_zauth(&aura_api.origin, &zauth.origin)
        .validate(&token)
        .await
        .expect("gateway token taken");
    assert_eq!(claims.user_id(), Some("user-1"));
    assert_eq!(zauth.fetches(), 0);
}

#[tokio::test]
async fn a_token_claiming_zauth_but_signed_by_aura_api_is_refused() {
    let aura_api = JwksStub::serve(&[&KEY_A]).await;
    let zauth = JwksStub::serve(&[&KEY_B]).await;
    // aura-api's key, under its own key id, with zauth's claims.
    let token = KEY_A.sign(&zauth_claims());
    assert!(with_zauth(&aura_api.origin, &zauth.origin)
        .validate(&token)
        .await
        .is_err());
}
