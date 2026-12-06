use super::*;
use crate::crypto::hmac_sha256_hex;

const NOW: i64 = 1_760_000_000;

fn header(secret: &str, payload: &str, t: i64) -> String {
    let sig = hmac_sha256_hex(secret, &format!("{t}.{payload}")).unwrap();
    format!("t={t},v1={sig}")
}

#[test]
fn client_creation() {
    let client = StripeClient::new("sk_test_xxx", None).unwrap();
    assert!(client.webhook_secret.is_none());
}

#[test]
fn verifies_a_fresh_signature() {
    let h = header("whsec", "{}", NOW - 10);
    assert!(verify_stripe_signature("whsec", "{}", &h, NOW).is_ok());
    let client = StripeClient::new("sk_test_xxx", Some("whsec".into())).unwrap();
    assert!(client.verify_webhook_signature("{}", &h, NOW).is_ok());
}

#[test]
fn accepts_any_matching_v1_signature() {
    let good = header("whsec", "{}", NOW);
    let h = format!("t={NOW},v1=00ff,{}", good.split_once(',').unwrap().1);
    assert!(verify_stripe_signature("whsec", "{}", &h, NOW).is_ok());
}

#[test]
fn rejects_bad_signatures() {
    let cases = [
        header("other", "{}", NOW),
        header("whsec", "{\"x\":1}", NOW),
        format!("v1={}", hmac_sha256_hex("whsec", "{}").unwrap()),
        format!("t=abc,v1={}", hmac_sha256_hex("whsec", "abc.{}").unwrap()),
        format!("t={NOW}"),
        String::new(),
    ];
    for h in cases {
        let result = verify_stripe_signature("whsec", "{}", &h, NOW);
        assert!(matches!(result, Err(StripeError::InvalidSignature)), "{h}");
    }
}

#[test]
fn rejects_a_replay_older_than_the_tolerance() {
    let old = NOW - SIGNATURE_TOLERANCE_SECS - 1;
    let result = verify_stripe_signature("whsec", "{}", &header("whsec", "{}", old), NOW);
    assert!(matches!(result, Err(StripeError::StaleSignature { .. })));
    let edge = NOW - SIGNATURE_TOLERANCE_SECS;
    assert!(verify_stripe_signature("whsec", "{}", &header("whsec", "{}", edge), NOW).is_ok());
}

#[test]
fn needs_a_configured_secret() {
    let client = StripeClient::new("sk_test_xxx", None).unwrap();
    let result = client.verify_webhook_signature("{}", &header("x", "{}", NOW), NOW);
    assert!(matches!(result, Err(StripeError::Configuration(_))));
}
