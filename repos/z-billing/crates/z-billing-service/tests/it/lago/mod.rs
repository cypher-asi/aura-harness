//! Lago integration tests.
//!
//! These tests require a running Lago instance at localhost:3000.
//! Run with: `cargo test --package z-billing-service --test it lago:: -- --nocapture`
//!
//! Set up:
//! 1. Ensure Lago is running at localhost:3000
//! 2. Create .secrets/lago.json with API credentials
//! 3. Run: `cargo test --test it lago::`

use std::path::Path;
use z_billing_service::lago::{
    metrics, plans, CustomerInput, EventInput, LagoClient, LlmTokenUsage, SubscriptionInput,
};

/// Load Lago client from secrets file.
fn load_lago_client() -> Option<LagoClient> {
    // Try to load secrets from various paths
    let secret_paths = [
        "z-billing/.secrets/lago.json",
        "z-billing/service/.secrets/lago.json",
        ".secrets/lago.json",
        "../.secrets/lago.json",
    ];

    for path in &secret_paths {
        if Path::new(path).exists() {
            if let Ok(contents) = std::fs::read_to_string(path) {
                if let Ok(secrets) = serde_json::from_str::<serde_json::Value>(&contents) {
                    let api_url = secrets["api_url"].as_str()?;
                    let api_key = secrets["api_key"].as_str()?;
                    println!("Loaded Lago secrets from: {path}");
                    return LagoClient::new(api_url, api_key).ok();
                }
            }
        }
    }

    println!("No Lago secrets file found - skipping integration tests");
    None
}

/// Generate a unique test ID to avoid conflicts.
fn test_id() -> String {
    format!(
        "test_{}",
        &uuid::Uuid::new_v4().to_string().replace('-', "")[..12]
    )
}

// ============================================================================
// Customer Tests
// ============================================================================

#[tokio::test]
async fn test_create_customer() {
    let Some(client) = load_lago_client() else {
        println!("Skipping test - no Lago client available");
        return;
    };

    let customer_id = test_id();
    println!("Creating customer: {customer_id}");

    let input = CustomerInput {
        external_id: customer_id.clone(),
        name: format!("Test Customer {customer_id}"),
        email: Some(format!("{customer_id}@test.example.com")),
        billing_configuration: None,
        metadata: None,
    };

    let result = client.create_customer(input).await;

    match result {
        Ok(customer) => {
            println!("✓ Customer created successfully!");
            println!("  Lago ID: {}", customer.lago_id);
            println!("  External ID: {}", customer.external_id);
            println!("  Name: {:?}", customer.name);
            println!("  Email: {:?}", customer.email);
            assert_eq!(customer.external_id, customer_id);
        }
        Err(e) => {
            panic!("Failed to create customer: {e}");
        }
    }
}

#[tokio::test]
async fn test_get_customer() {
    let Some(client) = load_lago_client() else {
        println!("Skipping test - no Lago client available");
        return;
    };

    // First create a customer
    let customer_id = test_id();
    println!("Creating customer for get test: {customer_id}");

    let input = CustomerInput {
        external_id: customer_id.clone(),
        name: format!("Get Test Customer {customer_id}"),
        email: Some(format!("{customer_id}@test.example.com")),
        billing_configuration: None,
        metadata: None,
    };

    client
        .create_customer(input)
        .await
        .expect("Failed to create customer");

    // Now retrieve it
    println!("Retrieving customer: {customer_id}");
    let result = client.get_customer(&customer_id).await;

    match result {
        Ok(Some(customer)) => {
            println!("✓ Customer retrieved successfully!");
            println!("  Lago ID: {}", customer.lago_id);
            println!("  External ID: {}", customer.external_id);
            assert_eq!(customer.external_id, customer_id);
        }
        Ok(None) => {
            panic!("Customer not found after creation");
        }
        Err(e) => {
            panic!("Failed to get customer: {e}");
        }
    }
}

#[tokio::test]
async fn test_get_nonexistent_customer() {
    let Some(client) = load_lago_client() else {
        println!("Skipping test - no Lago client available");
        return;
    };

    let fake_id = format!("nonexistent_{}", test_id());
    println!("Getting nonexistent customer: {fake_id}");

    let result = client.get_customer(&fake_id).await;

    match result {
        Ok(None) => {
            println!("✓ Correctly returned None for nonexistent customer");
        }
        Ok(Some(_)) => {
            panic!("Unexpectedly found a nonexistent customer");
        }
        Err(e) => {
            // Some versions of Lago return an error instead of 404
            println!("Got error (may be expected): {e}");
        }
    }
}

mod events;
