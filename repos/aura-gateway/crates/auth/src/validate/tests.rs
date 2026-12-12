use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use serde_json::json;

use super::{TokenValidator, SELF_SIGNED_KID};
use crate::test_support::{gateway_claims, JwksStub, KEY_A};

const COOKIE_SECRET: &str = "cookie-secret";

fn validator(aura_api_origin: &str) -> TokenValidator {
    TokenValidator::new(
        "example.auth0.test".to_string(),
        "aura-gateway-tests".to_string(),
        COOKIE_SECRET.to_string(),
    )
    .with_aura_api_origin(aura_api_origin)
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
