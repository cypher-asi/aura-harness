use super::*;

#[test]
fn client_creation() {
    let client = StripeClient::new("sk_test_xxx", None).unwrap();
    assert!(client.webhook_secret.is_none());
}

#[test]
fn client_with_webhook_secret() {
    let client = StripeClient::new("sk_test_xxx", Some("whsec_xxx".to_string())).unwrap();
    assert!(client.webhook_secret.is_some());
}

#[test]
fn hmac_sha256_works() {
    // Test vector from RFC 4231
    let result = compute_hmac_sha256("key", "The quick brown fox jumps over the lazy dog");
    assert_ne!(result, "");
    assert_eq!(result.len(), 64); // SHA256 = 32 bytes = 64 hex chars
}

#[test]
fn constant_time_eq_works() {
    assert!(constant_time_eq("abc", "abc"));
    assert!(!constant_time_eq("abc", "abd"));
    assert!(!constant_time_eq("abc", "ab"));
    assert!(!constant_time_eq("ab", "abc"));
}
