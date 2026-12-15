use std::time::Duration;

use serde_json::json;

use super::AuraApiTokens;
use crate::jwks::JwksTiming;
use crate::test_support::{gateway_claims, now, JwksStub, KEY_A, KEY_B};

/// Unknown key ids may refetch at once.
const EAGER: JwksTiming = JwksTiming {
    ttl: Duration::from_secs(300),
    min_refresh: Duration::ZERO,
};

/// Unknown key ids never refetch within a test.
const THROTTLED: JwksTiming = JwksTiming {
    ttl: Duration::from_secs(300),
    min_refresh: Duration::from_secs(3600),
};

async fn check(tokens: &AuraApiTokens, token: &str) -> Result<String, String> {
    let kid = jsonwebtoken::decode_header(token)
        .map_err(|e| e.to_string())?
        .kid;
    tokens
        .validate(token, kid.as_deref())
        .await
        .map(|claims| claims.user_id().unwrap_or_default().to_string())
}

#[tokio::test]
async fn a_current_gateway_token_bills_its_subject() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&stub.origin, EAGER);
    let token = KEY_A.sign(&gateway_claims(&stub.origin));
    assert_eq!(check(&tokens, &token).await, Ok("user-1".to_string()));
}

#[tokio::test]
async fn an_id_claim_does_not_replace_the_subject() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&stub.origin, EAGER);
    let mut claims = gateway_claims(&stub.origin);
    claims["id"] = json!("someone-else");
    let token = KEY_A.sign(&claims);
    assert_eq!(check(&tokens, &token).await, Ok("user-1".to_string()));
}

#[tokio::test]
async fn a_trailing_slash_on_the_origin_is_ignored() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&format!("{}/", stub.origin), EAGER);
    let token = KEY_A.sign(&gateway_claims(&stub.origin));
    assert!(check(&tokens, &token).await.is_ok());
}

#[tokio::test]
async fn bad_claims_are_refused() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&stub.origin, EAGER);
    let origin = stub.origin.clone();
    let cases: [(&str, &str, serde_json::Value); 8] = [
        // A hub token: same key, aura-api's own origin as the audience.
        ("hub token audience", "aud", json!(origin)),
        ("another audience", "aud", json!("zid-audience")),
        ("another issuer", "iss", json!("https://evil.example")),
        ("expired", "exp", json!(now() - 3600)),
        ("empty subject", "sub", json!("")),
        ("no subject", "sub", serde_json::Value::Null),
        ("no expiry", "exp", serde_json::Value::Null),
        ("no audience", "aud", serde_json::Value::Null),
    ];
    for (case, field, value) in cases {
        let mut claims = gateway_claims(&origin);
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
    let tokens = AuraApiTokens::new(&stub.origin, EAGER);
    // Key B's signature under key A's id.
    let token = KEY_B.sign_as(KEY_A.kid, &gateway_claims(&stub.origin));
    let refused = check(&tokens, &token)
        .await
        .expect_err("forged token taken");
    assert!(refused.contains("validation failed"), "{refused}");
}

#[tokio::test]
async fn a_tampered_token_is_refused() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&stub.origin, EAGER);
    let token = KEY_A.sign(&gateway_claims(&stub.origin));
    let mut other = gateway_claims(&stub.origin);
    other["sub"] = json!("user-2");
    let other = KEY_A.sign(&other);
    // user-2's claims with user-1's signature.
    let parts: Vec<&str> = token.split('.').collect();
    let other_parts: Vec<&str> = other.split('.').collect();
    let spliced = format!("{}.{}.{}", parts[0], other_parts[1], parts[2]);
    assert!(check(&tokens, &spliced).await.is_err());
}

#[tokio::test]
async fn a_token_without_a_key_id_is_refused() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&stub.origin, EAGER);
    let token = KEY_A.sign(&gateway_claims(&stub.origin));
    assert!(tokens.validate(&token, None).await.is_err());
    assert_eq!(stub.fetches(), 0);
}

#[tokio::test]
async fn keys_are_cached() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&stub.origin, EAGER);
    let token = KEY_A.sign(&gateway_claims(&stub.origin));
    for _ in 0..3 {
        assert!(check(&tokens, &token).await.is_ok());
    }
    assert_eq!(stub.fetches(), 1);
}

#[tokio::test]
async fn an_unknown_key_id_fetches_the_rotated_set() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&stub.origin, EAGER);
    let old = KEY_A.sign(&gateway_claims(&stub.origin));
    assert!(check(&tokens, &old).await.is_ok());

    stub.publish(&[&KEY_A, &KEY_B]);
    let new = KEY_B.sign(&gateway_claims(&stub.origin));
    assert_eq!(check(&tokens, &new).await, Ok("user-1".to_string()));
    assert_eq!(stub.fetches(), 2);
}

#[tokio::test]
async fn unknown_key_ids_refetch_at_most_once_per_interval() {
    let stub = JwksStub::serve(&[&KEY_A]).await;
    let tokens = AuraApiTokens::new(&stub.origin, THROTTLED);
    let made_up = KEY_A.sign_as("made-up", &gateway_claims(&stub.origin));
    for _ in 0..3 {
        assert!(check(&tokens, &made_up).await.is_err());
    }
    assert_eq!(stub.fetches(), 1);
}

#[tokio::test]
async fn an_unreachable_key_set_refuses() {
    let tokens = AuraApiTokens::new("http://127.0.0.1:9", EAGER);
    let token = KEY_A.sign(&gateway_claims("http://127.0.0.1:9"));
    let refused = check(&tokens, &token).await.expect_err("taken offline");
    assert!(refused.contains("JWKS fetch failed"), "{refused}");
}
