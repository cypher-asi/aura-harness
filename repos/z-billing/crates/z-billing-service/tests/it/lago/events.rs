//! Usage events, subscriptions and the connection check.

use super::*;

/// A new Lago customer subscribed to the standard plan (usage events need
/// one); returns the customer's external ID.
async fn subscribed_customer(client: &LagoClient, label: &str) -> String {
    let customer_id = test_id();
    println!("Creating customer for {label}: {customer_id}");
    let input = CustomerInput {
        external_id: customer_id.clone(),
        name: format!("{label} {customer_id}"),
        email: None,
        billing_configuration: None,
        metadata: None,
    };
    client
        .create_customer(input)
        .await
        .expect("Failed to create customer");
    let subscription_id = format!("sub_{}", test_id());
    let sub_input = SubscriptionInput {
        external_customer_id: customer_id.clone(),
        plan_code: plans::STANDARD.to_string(),
        external_id: Some(subscription_id.clone()),
        name: Some(format!("Test Subscription {subscription_id}")),
        billing_time: Some("calendar".to_string()),
    };
    client
        .create_subscription(sub_input)
        .await
        .expect("Failed to create subscription");
    customer_id
}

/// Print how a send went; a failure usually means Lago lacks the metric.
fn report<E: std::fmt::Display>(what: &str, metric: &str, result: Result<(), E>) {
    match result {
        Ok(()) => println!("✓ {what} sent successfully!"),
        Err(e) => {
            println!("{what} send failed: {e}");
            println!("Make sure {metric} is added as a charge to the 'standard' plan.");
        }
    }
}

// ============================================================================
// Usage Event Tests
// ============================================================================

#[tokio::test]
async fn test_send_usage_event() {
    let Some(client) = load_lago_client() else {
        println!("Skipping test - no Lago client available");
        return;
    };
    let customer_id = subscribed_customer(&client, "Event Test Customer").await;
    let event_id = format!("evt_{}", test_id());
    let event = EventInput {
        transaction_id: event_id.clone(),
        external_customer_id: customer_id,
        code: metrics::LLM_INPUT_TOKENS.to_string(),
        timestamp: chrono::Utc::now().timestamp().to_string(), // Unix timestamp
        properties: Some(serde_json::json!({
            "tokens": 1000,
            "provider": "anthropic",
            "model": "claude-3-5-sonnet",
        })),
        external_subscription_id: None,
    };
    match client.send_event(event).await {
        Ok(event) => {
            println!(
                "✓ Event sent: Lago ID {}, code {}",
                event.lago_id, event.code
            );
            assert_eq!(event.transaction_id, event_id);
        }
        // Expected until the billable metrics exist in Lago.
        Err(e) => println!("Event send failed (might need to set up billable metrics): {e}"),
    }
}

/// Send `input` and `output` LLM tokens for a fresh customer.
async fn send_llm_tokens(label: &str, input_tokens: u64, output_tokens: u64) {
    let Some(client) = load_lago_client() else {
        println!("Skipping test - no Lago client available");
        return;
    };
    let customer_id = subscribed_customer(&client, label).await;
    let tx_id = format!("llm_{}", test_id());
    let usage = LlmTokenUsage {
        provider: "anthropic",
        model: "claude-3-5-sonnet",
        agent_id: Some("agent_test_123"),
        input_tokens,
        output_tokens,
    };
    let result = client.send_llm_usage(&tx_id, &customer_id, &usage).await;
    report(label, "the llm token metrics", result);
}

#[tokio::test]
async fn test_send_llm_input_tokens() {
    send_llm_tokens("LLM Input Tokens Test", 1000, 0).await;
}

#[tokio::test]
async fn test_send_llm_output_tokens() {
    send_llm_tokens("LLM Output Tokens Test", 0, 500).await;
}

/// Send `cpu_hours` and `memory_gb_hours` for a fresh customer.
async fn send_compute(label: &str, metric: &str, cpu_hours: f64, memory_gb_hours: f64) {
    let Some(client) = load_lago_client() else {
        println!("Skipping test - no Lago client available");
        return;
    };
    let customer_id = subscribed_customer(&client, label).await;
    let tx_id = format!("compute_{}", test_id());
    let result = client
        .send_compute_usage(
            &tx_id,
            &customer_id,
            Some("agent_compute_test"),
            cpu_hours,
            memory_gb_hours,
        )
        .await;
    report(label, metric, result);
}

#[tokio::test]
async fn test_send_cpu_hours() {
    send_compute("CPU Hours Test", "cpu_hours", 2.5, 0.0).await;
}

#[tokio::test]
async fn test_send_memory_gb_hours() {
    send_compute("Memory GB Hours Test", "memory_gb_hours", 0.0, 4.0).await;
}

// ============================================================================
// Subscription Tests
// ============================================================================

#[tokio::test]
async fn test_create_subscription() {
    let Some(client) = load_lago_client() else {
        println!("Skipping test - no Lago client available");
        return;
    };

    // First create a customer
    let customer_id = test_id();
    println!("Creating customer for subscription test: {customer_id}");

    let input = CustomerInput {
        external_id: customer_id.clone(),
        name: format!("Subscription Test {customer_id}"),
        email: None,
        billing_configuration: None,
        metadata: None,
    };

    client
        .create_customer(input)
        .await
        .expect("Failed to create customer");

    // Create a subscription
    let subscription_id = format!("sub_{}", test_id());
    println!(
        "Creating subscription: {} for plan '{}'",
        subscription_id,
        plans::STANDARD
    );

    let sub_input = SubscriptionInput {
        external_customer_id: customer_id.clone(),
        plan_code: plans::STANDARD.to_string(),
        external_id: Some(subscription_id.clone()),
        name: Some(format!("Test Subscription {subscription_id}")),
        billing_time: Some("calendar".to_string()),
    };

    let result = client.create_subscription(sub_input).await;

    match result {
        Ok(subscription) => {
            println!("✓ Subscription created successfully!");
            println!("  Lago ID: {}", subscription.lago_id);
            println!("  External ID: {}", subscription.external_id);
            println!("  Plan Code: {}", subscription.plan_code);
            println!("  Status: {}", subscription.status);
            assert_eq!(subscription.external_id, subscription_id);
        }
        Err(e) => {
            println!("Subscription creation failed (might need to set up plans): {e}");
            println!(
                "This is expected if the '{}' plan hasn't been created in Lago.",
                plans::STANDARD
            );
        }
    }
}

// ============================================================================
// Connection Health Test
// ============================================================================

#[tokio::test]
async fn test_lago_connection() {
    let Some(client) = load_lago_client() else {
        println!("Skipping test - no Lago client available");
        return;
    };

    println!("Testing Lago connection by creating and retrieving a customer...");

    let customer_id = test_id();
    let input = CustomerInput {
        external_id: customer_id.clone(),
        name: "Connection Test".to_string(),
        email: None,
        billing_configuration: None,
        metadata: None,
    };

    match client.create_customer(input).await {
        Ok(customer) => {
            println!("✓ Lago connection successful!");
            println!("  Created customer: {}", customer.lago_id);
        }
        Err(e) => {
            panic!("✗ Lago connection failed: {e}");
        }
    }
}

// ============================================================================
// Run All Tests Summary
// ============================================================================

/// This is a meta-test that provides instructions.
#[test]
fn test_instructions() {
    println!();
    println!("{}", "=".repeat(70));
    println!("LAGO INTEGRATION TESTS");
    println!("{}", "=".repeat(70));
    println!();
    println!("Prerequisites:");
    println!("  1. Lago running at localhost:3000");
    println!("  2. .secrets/lago.json with API credentials");
    println!();
    println!("To run all tests with output:");
    println!("  cargo test --package z-billing-service --test it lago:: -- --nocapture");
    println!();
    println!("To run a specific test:");
    println!("  cargo test --package z-billing-service --test it lago::test_create_customer -- --nocapture");
    println!();
    println!("Note: Some tests may fail if billable metrics or plans");
    println!("haven't been set up in Lago yet. This is expected.");
    println!("{}", "=".repeat(70));
    println!();
}
