use super::*;
use ed25519_dalek::SigningKey;
use serde_json::json;

const NOW: u64 = 1_800_000_000;
const URL: &str = "https://api.aura.test/v1/hub/heartbeat";
const TOKEN: &str = "the.hub.token";

fn hub_key() -> SigningKey {
    SigningKey::from_bytes(&[4; 32])
}

fn jkt() -> String {
    jose::thumbprint(&hub_key().verifying_key())
}

fn proof_with(key: &SigningKey, claims: &serde_json::Value) -> String {
    let header = json!({ "typ": "dpop+jwt", "alg": "EdDSA", "jwk": Jwk::of(&key.verifying_key()) });
    jose::sign(key, &header, claims).unwrap()
}

fn claims() -> serde_json::Value {
    json!({ "htm": "POST", "htu": URL, "iat": NOW, "jti": "p1", "ath": jose::sha256_b64(TOKEN) })
}

fn with(field: &str, value: serde_json::Value) -> serde_json::Value {
    let mut claims = claims();
    claims[field] = value;
    claims
}

fn target(jkt: &str) -> ProofTarget<'_> {
    ProofTarget {
        method: "POST",
        url: URL,
        token: TOKEN,
        jkt,
    }
}

#[test]
fn a_proof_by_the_tokens_key_for_this_request_passes() {
    let jkt = jkt();
    let proof = proof_with(&hub_key(), &claims());
    assert_eq!(check_proof(&proof, target(&jkt), NOW + 30).unwrap(), "p1");
    let with_query = proof_with(&hub_key(), &with("htu", json!(format!("{URL}?a=1"))));
    assert!(check_proof(&with_query, target(&jkt), NOW).is_ok());
}

#[test]
fn a_proof_for_anything_else_is_refused() {
    let jkt = jkt();
    let other_key = SigningKey::from_bytes(&[5; 32]);
    for (why, proof) in [
        ("another key", proof_with(&other_key, &claims())),
        ("method", proof_with(&hub_key(), &with("htm", json!("GET")))),
        (
            "url",
            proof_with(
                &hub_key(),
                &with("htu", json!("https://api.aura.test/v1/notes")),
            ),
        ),
        ("old", proof_with(&hub_key(), &with("iat", json!(NOW - 61)))),
        (
            "future",
            proof_with(&hub_key(), &with("iat", json!(NOW + 61))),
        ),
        (
            "token",
            proof_with(&hub_key(), &with("ath", json!(jose::sha256_b64("other")))),
        ),
        ("jti", proof_with(&hub_key(), &with("jti", json!("")))),
    ] {
        assert!(check_proof(&proof, target(&jkt), NOW).is_err(), "{why}");
    }
    let header =
        json!({ "typ": "JWT", "alg": "EdDSA", "jwk": Jwk::of(&hub_key().verifying_key()) });
    let not_dpop = jose::sign(&hub_key(), &header, &claims()).unwrap();
    assert!(check_proof(&not_dpop, target(&jkt), NOW).is_err());
}

fn assertion(claims: &serde_json::Value) -> String {
    jose::sign(&hub_key(), &json!({ "alg": "EdDSA", "typ": "JWT" }), claims).unwrap()
}

const AUD: &str = "https://api.aura.test/v1/hub/token";

fn assertion_claims() -> serde_json::Value {
    json!({ "iss": Uuid::from_u128(7), "sub": "user-1", "aud": AUD, "jti": "a1", "iat": NOW, "exp": NOW + 60 })
}

#[test]
fn an_assertion_names_its_hub_and_passes_with_its_key() {
    let token = assertion(&assertion_claims());
    assert_eq!(
        assertion_subject(&token).unwrap(),
        (Uuid::from_u128(7), "user-1".to_string())
    );
    let key = hub_key().verifying_key();
    let claims = check_assertion(&token, &key, AUD, NOW + 10).unwrap();
    assert_eq!(claims.jti, "a1");
}

#[test]
fn a_long_lived_stale_foreign_or_misaddressed_assertion_is_refused() {
    let key = hub_key().verifying_key();
    let mut long = assertion_claims();
    long["exp"] = json!(NOW + 61);
    let mut aud = assertion_claims();
    aud["aud"] = json!("https://evil.test/v1/hub/token");
    for (why, claims, now) in [
        ("lives too long", long, NOW),
        ("another audience", aud, NOW),
        ("expired", assertion_claims(), NOW + 60 + 30),
        ("future", assertion_claims(), NOW - 31),
    ] {
        assert!(
            check_assertion(&assertion(&claims), &key, AUD, now).is_err(),
            "{why}"
        );
    }
    let foreign = SigningKey::from_bytes(&[5; 32]).verifying_key();
    let token = assertion(&assertion_claims());
    assert!(check_assertion(&token, &foreign, AUD, NOW).is_err());
}
