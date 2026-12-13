use std::time::Duration;

use serde_json::json;

use super::{ZauthConfig, ZauthTokens};
use crate::jwks::JwksTiming;
use crate::test_support::{
    now, zauth_claims, JwksStub, KEY_A, KEY_B, ZAUTH_TEST_AUDIENCE, ZAUTH_TEST_ISSUER,
};

const EAGER: JwksTiming = JwksTiming {
    ttl: Duration::from_secs(300),
    min_refresh: Duration::ZERO,
};

const IDENTITY: &str = "0190a0a0-0000-7000-8000-00000000000a";

fn config(url: &str) -> ZauthConfig {
    ZauthConfig {
        url: url.to_string(),
        issuer: ZAUTH_TEST_ISSUER.to_string(),
        audience: ZAUTH_TEST_AUDIENCE.to_string(),
    }
}

async fn check(tokens: &ZauthTokens, token: &str) -> Result<String, String> {
    let kid = jsonwebtoken::decode_header(token)
        .map_err(|e| e.to_string())?
        .kid;
    tokens
        .validate(token, kid.as_deref())
        .await
        .map(|claims| claims.user_id().unwrap_or_default().to_string())
}

#[test]
fn the_defaults_are_zauths_production_values() {
    let config = ZauthConfig::default();
    assert_eq!(config.url, "https://zauth.zero.tech");
    assert_eq!(config.issuer, "https://zauth.zero.tech");
    assert_eq!(config.audience, "zero-vault");
}

#[tokio::test]
async fn a_current_zauth_token_bills_its_identity() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = ZauthTokens::new(&config(&stub.origin), EAGER);
    let token = KEY_A.sign(&zauth_claims());
    assert_eq!(check(&tokens, &token).await, Ok(IDENTITY.to_string()));
}

#[tokio::test]
async fn a_single_string_audience_is_the_same_claim() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = ZauthTokens::new(&config(&format!("{}/", stub.origin)), EAGER);
    let mut claims = zauth_claims();
    claims["aud"] = json!(ZAUTH_TEST_AUDIENCE);
    assert!(check(&tokens, &KEY_A.sign(&claims)).await.is_ok());
}

#[tokio::test]
async fn bad_claims_are_refused() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = ZauthTokens::new(&config(&stub.origin), EAGER);
    let cases: [(&str, &str, serde_json::Value); 8] = [
        // A token zauth issued for another service is not a sign-in here.
        ("another audience", "aud", json!(["another-service"])),
        ("another issuer", "iss", json!("https://evil.example")),
        ("expired", "exp", json!(now() - 3600)),
        ("not yet valid", "nbf", json!(now() + 3600)),
        ("empty subject", "sub", json!("")),
        ("no subject", "sub", serde_json::Value::Null),
        ("no expiry", "exp", serde_json::Value::Null),
        ("no audience", "aud", serde_json::Value::Null),
    ];
    for (case, field, value) in cases {
        let mut claims = zauth_claims();
        match value {
            serde_json::Value::Null => {
                claims.as_object_mut().expect("an object").remove(field);
            }
            value => claims[field] = value,
        }
        let token = KEY_A.sign(&claims);
        assert!(check(&tokens, &token).await.is_err(), "{case} was taken");
    }
}

#[tokio::test]
async fn a_signature_by_another_key_is_refused() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = ZauthTokens::new(&config(&stub.origin), EAGER);
    let token = KEY_B.sign_as(KEY_A.kid, &zauth_claims());
    let refused = check(&tokens, &token)
        .await
        .expect_err("forged token taken");
    assert!(
        refused.contains("zauth token validation failed"),
        "{refused}"
    );
}

#[tokio::test]
async fn a_token_without_a_key_id_is_refused_without_a_fetch() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = ZauthTokens::new(&config(&stub.origin), EAGER);
    let token = KEY_A.sign(&zauth_claims());
    assert!(tokens.validate(&token, None).await.is_err());
    assert_eq!(stub.fetches(), 0);
}
