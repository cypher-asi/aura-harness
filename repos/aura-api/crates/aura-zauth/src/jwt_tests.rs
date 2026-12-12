use super::*;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};

const NOW: u64 = 1_800_000_000;
const ISSUER: &str = "https://zid.zero.tech";
const AUDIENCE: &str = "zero-vault";

fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

fn part(value: &Value) -> String {
    URL_SAFE_NO_PAD.encode(value.to_string())
}

/// A token over `header` and `claims`, signed with `signer`.
fn token(signer: &SigningKey, header: &Value, claims: &Value) -> String {
    let signed = format!("{}.{}", part(header), part(claims));
    let signature = signer.sign(signed.as_bytes());
    format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature.to_bytes()))
}

fn header() -> Value {
    json!({ "alg": "EdDSA", "typ": "JWT", "kid": "key_epoch_1" })
}

fn claims() -> Value {
    json!({
        "iss": ISSUER,
        "sub": "c6c5ac40-75bb-425c-b31c-03d9e223f94d",
        "aud": [AUDIENCE],
        "iat": NOW - 10,
        "nbf": NOW - 10,
        "exp": NOW + 890,
        "jti": "j",
        "session_id": "s",
    })
}

fn check(token: &str) -> Result<String, AuthError> {
    let parsed = parse(token)?;
    let expected = Expected {
        issuer: ISSUER,
        audience: AUDIENCE,
    };
    verify(&parsed, &key(7).verifying_key(), &expected, NOW).map(|verified| verified.sub)
}

fn verified(claims: &Value) -> Verified {
    let signed = token(&key(7), &header(), claims);
    let expected = Expected {
        issuer: ISSUER,
        audience: AUDIENCE,
    };
    verify(
        &parse(&signed).unwrap(),
        &key(7).verifying_key(),
        &expected,
        NOW,
    )
    .unwrap()
}

fn with(field: &str, value: Value) -> Value {
    let mut claims = claims();
    claims[field] = value;
    claims
}

#[test]
fn a_token_zauth_signed_names_its_subject() {
    let good = token(&key(7), &header(), &claims());
    assert_eq!(parse(&good).unwrap().kid, "key_epoch_1");
    assert_eq!(
        check(&good).unwrap(),
        "c6c5ac40-75bb-425c-b31c-03d9e223f94d"
    );
    let one_audience = token(&key(7), &header(), &with("aud", json!(AUDIENCE)));
    assert!(check(&one_audience).is_ok());
}

#[test]
fn the_session_and_the_sign_in_time_are_read() {
    let plain = verified(&claims());
    assert_eq!(plain.session_id.as_deref(), Some("s"));
    assert_eq!(
        plain.authenticated_at,
        Some(NOW - 10),
        "iat without auth_time"
    );

    let with_auth_time = verified(&with("auth_time", json!(NOW - 500)));
    assert_eq!(with_auth_time.authenticated_at, Some(NOW - 500));

    let mut bare = claims();
    for field in ["iat", "session_id"] {
        bare.as_object_mut().unwrap().remove(field);
    }
    let bare = verified(&bare);
    assert_eq!((bare.session_id, bare.authenticated_at), (None, None));
    assert_eq!(verified(&with("session_id", json!(" "))).session_id, None);
}

#[test]
fn wrong_claims_are_refused() {
    for (why, claims) in [
        ("another issuer", with("iss", json!("https://evil.example"))),
        ("another audience", with("aud", json!(["another-service"]))),
        ("expired", with("exp", json!(NOW - 61))),
        ("not yet valid", with("nbf", json!(NOW + 61))),
        ("blank subject", with("sub", json!(" "))),
        ("no subject", {
            let mut c = claims();
            c.as_object_mut().unwrap().remove("sub");
            c
        }),
        ("no expiry", {
            let mut c = claims();
            c.as_object_mut().unwrap().remove("exp");
            c
        }),
    ] {
        let bad = token(&key(7), &header(), &claims);
        assert_eq!(check(&bad), Err(AuthError::Refused), "{why}");
    }
}

#[test]
fn clock_skew_within_the_leeway_is_allowed() {
    let late = token(&key(7), &header(), &with("exp", json!(NOW - 59)));
    let early = token(&key(7), &header(), &with("nbf", json!(NOW + 59)));
    assert!(check(&late).is_ok());
    assert!(check(&early).is_ok());
}

#[test]
fn another_key_or_a_changed_token_is_refused() {
    let foreign = token(&key(9), &header(), &claims());
    assert_eq!(check(&foreign), Err(AuthError::Refused));

    let good = token(&key(7), &header(), &claims());
    let (_, signature) = good.rsplit_once('.').unwrap();
    let forged = format!(
        "{}.{}.{signature}",
        part(&header()),
        part(&with("sub", json!("someone-else")))
    );
    assert_eq!(check(&forged), Err(AuthError::Refused));
}

#[test]
fn only_eddsa_with_a_key_id_is_read() {
    for header in [
        json!({ "alg": "HS256", "kid": "key_epoch_1" }),
        json!({ "alg": "none", "kid": "key_epoch_1" }),
        json!({ "alg": "RS256", "kid": "key_epoch_1" }),
        json!({ "alg": "EdDSA" }),
        json!({ "alg": "EdDSA", "kid": "" }),
    ] {
        let bad = token(&key(7), &header, &claims());
        assert!(parse(&bad).is_err(), "{header}");
    }
}

#[test]
fn what_is_not_a_jwt_is_refused() {
    let long = "a".repeat(MAX_TOKEN_LEN + 1);
    for bad in ["", "abc", "a.b", "a.b.c", "!!.??.%%", long.as_str()] {
        assert!(check(bad).is_err(), "{bad}");
    }
}
