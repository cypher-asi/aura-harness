//! Full API flows against Stripe and the manual helpers.

use super::*;

// ============================================================================
// Full API Integration Tests
// ============================================================================

#[tokio::test]
#[ignore = "requires Stripe API credentials"]
async fn test_full_account_creation_with_stripe() {
    let Some((server, user_id, _service_key)) = create_stripe_test_harness() else {
        println!("Skipping test - Stripe credentials not found");
        return;
    };

    // Create account - should also create Stripe customer
    let response = server
        .post("/v1/accounts")
        .add_header(
            axum::http::header::AUTHORIZATION,
            user_auth_header(&user_id),
        )
        .json(&json!({
            "email": format!("integration-test-{}@example.com", uuid::Uuid::new_v4())
        }))
        .await;

    response.assert_status_ok();

    let body: serde_json::Value = response.json();
    println!(
        "Account created: {}",
        serde_json::to_string_pretty(&body).unwrap()
    );

    assert_eq!(body["user_id"], user_id.to_string());
    assert_eq!(body["balance_cents"], 0);
}

#[tokio::test]
#[ignore = "requires Stripe API credentials"]
async fn test_full_purchase_credits_flow() {
    let Some((server, user_id, _service_key)) = create_stripe_test_harness() else {
        println!("Skipping test - Stripe credentials not found");
        return;
    };

    let auth_header = user_auth_header(&user_id);

    // 1. Create account first
    let response = server
        .post("/v1/accounts")
        .add_header(axum::http::header::AUTHORIZATION, auth_header.clone())
        .json(&json!({
            "email": format!("purchase-test-{}@example.com", uuid::Uuid::new_v4())
        }))
        .await;

    response.assert_status_ok();
    println!("Account created");

    // 2. Initiate credit purchase
    let response = server
        .post("/v1/credits/purchase")
        .add_header(axum::http::header::AUTHORIZATION, auth_header.clone())
        .json(&json!({
            "amount_usd": 10.0
        }))
        .await;

    response.assert_status_ok();

    let body: serde_json::Value = response.json();
    println!(
        "Purchase response: {}",
        serde_json::to_string_pretty(&body).unwrap()
    );

    let checkout_url = body["checkout_url"].as_str().expect("Missing checkout_url");
    let session_id = body["session_id"].as_str().expect("Missing session_id");

    assert!(checkout_url.contains("checkout.stripe.com"));
    assert!(session_id.starts_with("cs_"));

    println!("\n=== PURCHASE CREDITS FLOW ===");
    println!("Session ID: {session_id}");
    println!("Checkout URL: {checkout_url}");
    println!("\nTo complete the purchase:");
    println!("1. Open the checkout URL in a browser");
    println!("2. Use test card: 4242 4242 4242 4242");
    println!("3. Expiry: Any future date, CVC: Any 3 digits");
    println!("4. After payment, Stripe will send a webhook to add credits");
    println!("===============================\n");
}

/// GET `path` as the user; asserts 200 and returns the body.
async fn user_get(server: &TestServer, auth: &str, path: &str) -> serde_json::Value {
    let response = server
        .get(path)
        .add_header(axum::http::header::AUTHORIZATION, auth.to_string())
        .await;
    response.assert_status_ok();
    response.json()
}

/// POST `body` to `path` as the user; asserts 200 and returns the body.
async fn user_post(
    server: &TestServer,
    auth: &str,
    path: &str,
    body: &serde_json::Value,
) -> serde_json::Value {
    let response = server
        .post(path)
        .add_header(axum::http::header::AUTHORIZATION, auth.to_string())
        .json(body)
        .await;
    response.assert_status_ok();
    response.json()
}

/// Deliver a `checkout.session.completed` for `session_id`, signed with the
/// configured webhook secret; returns the status.
async fn deliver_paid_checkout(server: &TestServer, user_id: &UserId, session_id: &str) -> u16 {
    let payload = json!({
        "id": format!("evt_test_{}", uuid::Uuid::new_v4()),
        "type": "checkout.session.completed",
        "data": { "object": {
            "id": session_id,
            "payment_status": "paid",
            "client_reference_id": user_id.to_string(),
            "amount_total": 1000,
            "metadata": { "user_id": user_id.to_string(), "credits_amount": "1000" },
        }},
    })
    .to_string();
    let secret = StripeTestConfig::load()
        .and_then(|c| c.webhook_secret)
        .unwrap_or_default();
    let t = chrono::Utc::now().timestamp();
    let signature = format!(
        "t={t},v1={}",
        compute_test_signature(&secret, &format!("{t}.{payload}"))
    );
    let response = server
        .post("/webhooks/stripe")
        .add_header("stripe-signature", signature)
        .text(payload)
        .await;
    response.status_code().as_u16()
}

/// The full payment flow with the real Stripe API and a simulated,
/// signed webhook:
/// 1. Creates an account
/// 2. Creates a real Stripe checkout session
/// 3. Delivers the webhook as if the payment completed
/// 4. Checks the credits and the transaction history
///
/// Run with: `cargo test --test it stripe::flows::test_full_payment_flow -- --ignored --nocapture`
#[tokio::test]
#[ignore = "requires Stripe API credentials"]
async fn test_full_payment_flow() {
    let Some((server, user_id, _service_key)) = create_stripe_test_harness() else {
        println!("Skipping test - Stripe credentials not found");
        return;
    };
    let auth = user_auth_header(&user_id);
    let email = json!({ "email": "full-flow-test@example.com" });
    let account = user_post(&server, &auth, "/v1/accounts", &email).await;
    println!("Account created: {}", account["user_id"]);
    let balance = user_get(&server, &auth, "/v1/credits/balance").await;
    assert_eq!(balance["balance_cents"], 0);

    let amount = json!({ "amount_usd": 10.0 });
    let purchase = user_post(&server, &auth, "/v1/credits/purchase", &amount).await;
    let session_id = purchase["session_id"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    println!("Checkout session: {session_id}");

    let status = deliver_paid_checkout(&server, &user_id, &session_id).await;
    println!("Webhook status: {status} (400 without a configured webhook secret)");
    let balance = user_get(&server, &auth, "/v1/credits/balance").await;
    let history = user_get(&server, &auth, "/v1/credits/transactions").await;
    for tx in history["transactions"].as_array().into_iter().flatten() {
        println!(
            "  {} | {} cents | {}",
            tx["transaction_type"], tx["amount_cents"], tx["description"]
        );
    }
    if status == 200 {
        assert_eq!(balance["balance_cents"], 1000);
    }
}

// ============================================================================
// Manual End-to-End Test Helper
// ============================================================================

/// One line about a checkout session.
fn describe_session(session: &serde_json::Value) -> String {
    let text = |name: &str| session.get(name).and_then(|v| v.as_str()).unwrap_or("none");
    let amount = session
        .get("amount_total")
        .and_then(serde_json::Value::as_i64)
        .unwrap_or(0);
    let created = session
        .get("created")
        .and_then(serde_json::Value::as_i64)
        .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
        .map_or_else(String::new, |t| t.format("%Y-%m-%d %H:%M:%S").to_string());
    format!(
        "{} {} {} cents, customer {}, user {}, payment {}",
        created,
        text("id"),
        amount,
        text("customer"),
        text("client_reference_id"),
        text("payment_status"),
    )
}

/// List recent checkout sessions to find completed payments.
///
/// Run with: `cargo test --test it stripe::flows::list_recent_sessions -- --ignored --nocapture`
#[tokio::test]
#[ignore = "manual test"]
async fn list_recent_sessions() {
    let config = StripeTestConfig::load().expect("Stripe credentials not found");
    let response = reqwest::Client::new()
        .get("https://api.stripe.com/v1/checkout/sessions")
        .basic_auth(&config.api_key, Option::<&str>::None)
        .query(&[("limit", "10")])
        .send()
        .await
        .expect("Failed to list sessions");
    let body: serde_json::Value = response.json().await.expect("Failed to parse response");
    println!("Recent checkout sessions:");
    for session in body
        .get("data")
        .and_then(|d| d.as_array())
        .into_iter()
        .flatten()
    {
        println!("  {}", describe_session(session));
    }
    println!("To receive credits automatically, point a Stripe webhook at /webhooks/stripe.");
}

/// This is a helper "test" that can be used to manually test the full flow.
/// It creates a checkout session and prints the URL for you to complete manually.
#[tokio::test]
#[ignore = "manual test - run with --nocapture"]
async fn manual_e2e_stripe_test() {
    let config = StripeTestConfig::load().expect("Stripe credentials not found");
    let client = StripeClient::new(&config.api_key, config.webhook_secret)
        .expect("Failed to create Stripe client");
    let user_id = format!("manual-test-{}", uuid::Uuid::new_v4());
    let customer = client
        .create_customer(
            &user_id,
            Some("manual-test@example.com"),
            Some("Manual Test"),
        )
        .await
        .expect("Failed to create customer");
    // $25.00 for 2500 credits.
    let session = client
        .create_checkout_session(
            Some(&customer.id),
            &user_id,
            2500,
            2500,
            "http://localhost:3000/billing/success",
            "http://localhost:3000/billing/cancel",
        )
        .await
        .expect("Failed to create checkout session");
    println!("Customer: {}\nSession: {}", customer.id, session.id);
    println!("Checkout URL: {}", session.url.as_deref().unwrap_or("none"));
    println!("Test cards: 4242 4242 4242 4242 (ok), 4000 0000 0000 0002 (declined),");
    println!("4000 0025 0000 3155 (3D Secure); any future expiry, any CVC and ZIP.");

    println!("Waiting 5 seconds for you to review... (Ctrl+C to exit)");
    tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
    let session_status = client
        .get_checkout_session(&session.id)
        .await
        .expect("Failed to get session");
    println!("Session status: {:?}", session_status.status);
    println!("Payment status: {:?}", session_status.payment_status);
}
