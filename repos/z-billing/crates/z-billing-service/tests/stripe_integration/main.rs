//! Stripe integration tests using real API calls.
//!
//! These tests require valid Stripe test API credentials in `.secrets/stripe.json`
//! or via environment variables.
//!
//! Run with: `cargo test --test stripe_integration -- --ignored --nocapture`
//!
//! Note: These tests use Stripe's test mode and test card numbers.
//! No real charges are made.

use std::sync::Arc;

use axum_test::TestServer;
use serde_json::json;
use tempfile::TempDir;

use z_billing_core::UserId;
use z_billing_service::{create_router, AppState, ServiceConfig, StripeClient};
use z_billing_store::RocksStore;

/// Test configuration that loads real Stripe credentials.
struct StripeTestConfig {
    api_key: String,
    webhook_secret: Option<String>,
}

impl StripeTestConfig {
    fn load() -> Option<Self> {
        // Try to load from environment first
        if let Ok(api_key) =
            std::env::var("STRIPE_API_KEY_TEST").or_else(|_| std::env::var("STRIPE_API_KEY"))
        {
            return Some(Self {
                api_key,
                webhook_secret: std::env::var("STRIPE_WEBHOOK_SECRET").ok(),
            });
        }

        // Try to load from secrets file
        let secret_paths = [
            ".secrets/stripe.json",
            "z-billing/.secrets/stripe.json",
            "../.secrets/stripe.json",
            "../../z-billing/.secrets/stripe.json",
        ];

        for path in &secret_paths {
            if let Ok(contents) = std::fs::read_to_string(path) {
                if let Ok(secrets) = serde_json::from_str::<serde_json::Value>(&contents) {
                    // Prefer api_key_test for testing, fall back to api_key
                    let api_key = secrets
                        .get("api_key_test")
                        .or_else(|| secrets.get("api_key"))
                        .and_then(|v| v.as_str());

                    if let Some(api_key) = api_key {
                        return Some(Self {
                            api_key: api_key.to_string(),
                            webhook_secret: secrets
                                .get("webhook_secret")
                                .and_then(|v| v.as_str())
                                .filter(|s| *s != "null" && !s.is_empty())
                                .map(String::from),
                        });
                    }
                }
            }
        }

        None
    }
}

/// Create a test harness with real Stripe integration.
fn create_stripe_test_harness() -> Option<(TestServer, TempDir, UserId, String)> {
    let config = StripeTestConfig::load()?;

    let temp_dir = TempDir::new().expect("Failed to create temp directory");
    let store = RocksStore::open(temp_dir.path()).expect("Failed to open store");

    let service_api_key = "test-service-key".to_string();

    let app_config = ServiceConfig {
        listen_addr: "127.0.0.1:0".into(),
        database_url: None,
        data_dir: temp_dir.path().to_string_lossy().to_string(),
        auth_base_url: "http://localhost".into(),
        auth_audience: "z-billing".into(),
        auth_cookie_secret: None,
        service_api_key: Some(service_api_key.clone()),
        admin_api_key: Some("test-admin-key".to_string()),
        lago_api_url: None,
        lago_api_key: None,
        lago_webhook_secret: None,
        lago_organization_id: None,
        stripe_api_key: Some(config.api_key),
        stripe_webhook_secret: config.webhook_secret,
        frontend_url: "http://localhost:3000".into(),
        cors_origins: vec!["*".into()],
        max_body_bytes: 1024 * 1024,
        request_timeout_seconds: 30,
        pricing: z_billing_core::PricingConfig::default(),
        zos_api_url: None,
        zos_api_internal_token: None,
        mixpanel_token: None,
        anthropic_admin_api_key: None,
    };

    let state = AppState::new(Arc::new(store), app_config);
    let router = create_router(state);
    let server = TestServer::new(router).expect("Failed to create test server");
    let test_user_id = UserId::generate();

    Some((server, temp_dir, test_user_id, service_api_key))
}

/// Get auth header for a user.
fn user_auth_header(user_id: &UserId) -> String {
    format!("Bearer test-token:{user_id}")
}

// ============================================================================
// Direct Stripe Client Tests
// ============================================================================

#[tokio::test]
#[ignore = "requires Stripe API credentials"]
async fn test_stripe_create_customer() {
    let config = StripeTestConfig::load().expect("Stripe credentials not found");
    let client = StripeClient::new(&config.api_key, config.webhook_secret)
        .expect("Failed to create Stripe client");

    let user_id = format!("test-user-{}", uuid::Uuid::new_v4());
    let email = format!("test-{}@example.com", uuid::Uuid::new_v4());

    let customer = client
        .create_customer(&user_id, Some(&email), Some("Test User"))
        .await
        .expect("Failed to create customer");

    println!("Created Stripe customer: {}", customer.id);
    assert!(customer.id.starts_with("cus_"));
    assert_eq!(customer.email.as_deref(), Some(email.as_str()));
    assert_eq!(customer.name.as_deref(), Some("Test User"));
}

#[tokio::test]
#[ignore = "requires Stripe API credentials"]
async fn test_stripe_create_checkout_session() {
    let config = StripeTestConfig::load().expect("Stripe credentials not found");
    let client = StripeClient::new(&config.api_key, config.webhook_secret)
        .expect("Failed to create Stripe client");

    let user_id = format!("test-user-{}", uuid::Uuid::new_v4());

    // First create a customer
    let customer = client
        .create_customer(&user_id, Some("checkout-test@example.com"), None)
        .await
        .expect("Failed to create customer");

    println!("Created customer: {}", customer.id);

    // Create a checkout session for $10.00 (1000 cents) = 1000 credits
    let session = client
        .create_checkout_session(
            Some(&customer.id),
            &user_id,
            1000, // $10.00
            1000, // 1000 credits
            "http://localhost:3000/billing/success?session_id={CHECKOUT_SESSION_ID}",
            "http://localhost:3000/billing/cancel",
        )
        .await
        .expect("Failed to create checkout session");

    println!("Created checkout session: {}", session.id);
    println!("Checkout URL: {:?}", session.url);

    assert!(session.id.starts_with("cs_"));
    assert!(session.url.is_some());

    let url = session.url.unwrap();
    assert!(url.contains("checkout.stripe.com"));

    println!("\n=== CHECKOUT SESSION CREATED ===");
    println!("Session ID: {}", session.id);
    println!("Checkout URL: {url}");
    println!("\nTo complete the payment flow:");
    println!("1. Open the URL above in a browser");
    println!("2. Use test card: 4242 4242 4242 4242");
    println!("3. Use any future expiry date and any CVC");
    println!("================================\n");
}

#[tokio::test]
#[ignore = "requires Stripe API credentials"]
async fn test_stripe_list_payment_intents() {
    let config = StripeTestConfig::load().expect("Stripe credentials not found");
    let client = StripeClient::new(&config.api_key, config.webhook_secret)
        .expect("Failed to create Stripe client");

    // First create a customer to list payments for
    let user_id = format!("test-user-{}", uuid::Uuid::new_v4());
    let customer = client
        .create_customer(&user_id, Some("payments-test@example.com"), None)
        .await
        .expect("Failed to create customer");

    // List payment intents (should be empty for a new customer)
    let payments = client
        .list_payment_intents(&customer.id, Some(10))
        .await
        .expect("Failed to list payment intents");

    println!(
        "Found {} payment intents for new customer",
        payments.data.len()
    );
    assert!(payments.data.is_empty()); // New customer has no payments
}

#[tokio::test]
#[ignore = "requires Stripe API credentials"]
async fn test_stripe_webhook_signature_verification() {
    let config = StripeTestConfig::load().expect("Stripe credentials not found");

    // Skip if no webhook secret
    let webhook_secret = if let Some(s) = &config.webhook_secret {
        s.clone()
    } else {
        println!("Skipping webhook test - no webhook_secret configured");
        return;
    };

    let client = StripeClient::new(&config.api_key, Some(webhook_secret.clone()))
        .expect("Failed to create Stripe client");

    // Create a test payload
    let payload = r#"{"id":"evt_test","type":"checkout.session.completed"}"#;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();

    // Compute the correct signature
    let signed_payload = format!("{timestamp}.{payload}");
    let signature = compute_test_signature(&webhook_secret, &signed_payload);
    let header = format!("t={timestamp},v1={signature}");

    // Verify it works
    let result = client.verify_webhook_signature(payload, &header);
    assert!(result.is_ok(), "Valid signature should verify");

    // Test with wrong signature
    let bad_header = format!("t={timestamp},v1=bad_signature");
    let result = client.verify_webhook_signature(payload, &bad_header);
    assert!(result.is_err(), "Invalid signature should fail");
}

/// Helper to compute test signature (same algorithm as client)
fn compute_test_signature(secret: &str, message: &str) -> String {
    use sha2::{Digest, Sha256};

    const BLOCK_SIZE: usize = 64;

    let key = secret.as_bytes();
    let message = message.as_bytes();

    let key = if key.len() > BLOCK_SIZE {
        let mut hasher = Sha256::new();
        hasher.update(key);
        hasher.finalize().to_vec()
    } else {
        key.to_vec()
    };

    let mut key_padded = [0u8; BLOCK_SIZE];
    key_padded[..key.len()].copy_from_slice(&key);

    let mut i_key_pad = [0x36u8; BLOCK_SIZE];
    let mut o_key_pad = [0x5cu8; BLOCK_SIZE];

    for i in 0..BLOCK_SIZE {
        i_key_pad[i] ^= key_padded[i];
        o_key_pad[i] ^= key_padded[i];
    }

    let mut inner_hasher = Sha256::new();
    inner_hasher.update(i_key_pad);
    inner_hasher.update(message);
    let inner_hash = inner_hasher.finalize();

    let mut outer_hasher = Sha256::new();
    outer_hasher.update(o_key_pad);
    outer_hasher.update(inner_hash);
    let hmac = outer_hasher.finalize();

    hex::encode(hmac)
}

mod flows;
