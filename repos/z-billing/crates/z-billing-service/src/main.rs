//! Z-Billing Service - HTTP API for Z Credits and Billing
//!
//! The binary: reads the configuration, connects to PostgreSQL, runs the
//! migrations and serves the API.

use std::sync::Arc;

use tracing_subscriber::{layer::SubscriberExt, util::SubscriberInitExt};

use z_billing_service::{anthropic_cost, create_router, AppState, ServiceConfig};
use z_billing_store::PgStore;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::registry()
        .with(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,z_billing=debug".into()),
        )
        .with(tracing_subscriber::fmt::layer())
        .init();

    tracing::info!("Starting Z-Billing Service");
    let config = ServiceConfig::from_env();
    tracing::info!(
        listen_addr = %config.listen_addr,
        lago_configured = %config.lago_api_url.is_some(),
        stripe_configured = %config.stripe_api_key.is_some(),
        "Service configuration loaded"
    );
    for warning in config.cors_origins.warnings() {
        tracing::warn!(setting = "CORS_ORIGINS", "{warning}");
    }
    let legacy_key_set = config
        .service_api_key
        .as_deref()
        .is_some_and(|k| !k.is_empty());
    for warning in config.service_keys.warnings(legacy_key_set) {
        tracing::warn!(setting = "SERVICE_API_KEYS", "{warning}");
    }

    let database_url = config
        .database_url
        .as_deref()
        .ok_or("DATABASE_URL is required")?;
    tracing::info!("Connecting to PostgreSQL");
    let store = PgStore::connect(database_url).await?;
    tracing::info!("Running database migrations");
    store.migrate().await?;
    tracing::info!("Migrations complete");

    let state = AppState::new(Arc::new(store), config.clone());
    anthropic_cost::spawn_daily_sync(&config);
    let app = create_router(state);

    tracing::info!(listen_addr = %config.listen_addr, "Starting HTTP server");
    let listener = tokio::net::TcpListener::bind(&config.listen_addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
