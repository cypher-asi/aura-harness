//! Application state.

use std::collections::HashSet;
use std::sync::Arc;

use tokio::sync::Mutex;
use z_billing_core::UserId;
use z_billing_store::Store;

use crate::config::ServiceConfig;
use crate::lago::LagoClient;
use crate::stripe::StripeClient;

/// Application state shared across handlers.
#[derive(Clone)]
pub struct AppState {
    /// The storage backend.
    pub store: Arc<dyn Store>,

    /// Service configuration.
    pub config: ServiceConfig,

    /// Lago client for usage reporting (optional).
    pub lago: Option<Arc<LagoClient>>,

    /// Stripe client for payments (optional).
    pub stripe: Option<Arc<StripeClient>>,

    /// Broadcast channel for real-time balance updates.
    pub balance_tx: tokio::sync::broadcast::Sender<String>,

    /// Users with an auto-refill running in this instance: spares the
    /// database a burst of refill claims from one instance. The guarantee
    /// of one charge per refill is the database claim
    /// (`handlers::usage::auto_refill`).
    pub refills_in_flight: Arc<Mutex<HashSet<UserId>>>,
}

impl AppState {
    /// Create a new application state.
    #[must_use]
    pub fn new(store: Arc<dyn Store>, config: ServiceConfig) -> Self {
        let lago = lago_client(&config);
        let stripe = stripe_client(&config);
        let (balance_tx, _) = tokio::sync::broadcast::channel::<String>(256);
        Self {
            store,
            config,
            lago,
            stripe,
            balance_tx,
            refills_in_flight: Arc::default(),
        }
    }

    /// Check if Lago is configured.
    #[must_use]
    pub fn has_lago(&self) -> bool {
        self.lago.is_some()
    }

    /// Check if Stripe is configured.
    #[must_use]
    pub fn has_stripe(&self) -> bool {
        self.stripe.is_some()
    }

    /// Push the user's new balance to their open `/ws/balance` sockets.
    /// Nobody listening is not an error.
    pub fn broadcast_balance(&self, user_id: &UserId, balance_cents: i64) {
        let message = serde_json::json!({
            "type": "balance.updated",
            "userId": user_id.to_string(),
            "balanceCents": balance_cents,
            "balanceFormatted": format_cents(balance_cents),
        });
        // `send` fails only when no WebSocket is subscribed.
        let _ = self.balance_tx.send(message.to_string());
    }
}

/// Cents as dollars, such as `$12.34` or `-$0.05`.
#[must_use]
pub fn format_cents(cents: i64) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let abs = cents.unsigned_abs();
    format!("{sign}${}.{:02}", abs / 100, abs % 100)
}

fn lago_client(config: &ServiceConfig) -> Option<Arc<LagoClient>> {
    let (Some(url), Some(key)) = (&config.lago_api_url, &config.lago_api_key) else {
        tracing::warn!("Lago not configured - usage events will not be forwarded");
        return None;
    };
    match LagoClient::new(url, key) {
        Ok(client) => {
            tracing::info!(lago_url = %url, "Lago integration enabled");
            Some(Arc::new(client))
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to create Lago client");
            None
        }
    }
}

fn stripe_client(config: &ServiceConfig) -> Option<Arc<StripeClient>> {
    let Some(key) = &config.stripe_api_key else {
        tracing::warn!("Stripe not configured - payments will not be available");
        return None;
    };
    match StripeClient::new(key, config.stripe_webhook_secret.clone()) {
        Ok(client) => {
            tracing::info!("Stripe integration enabled");
            Some(Arc::new(client))
        }
        Err(e) => {
            tracing::error!(error = %e, "Failed to create Stripe client");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::format_cents;

    #[test]
    fn formats_cents_as_dollars() {
        let cases = [
            (0, "$0.00"),
            (5, "$0.05"),
            (1234, "$12.34"),
            (-5, "-$0.05"),
            (i64::MIN, "-$92233720368547758.08"),
        ];
        for (cents, expected) in cases {
            assert_eq!(format_cents(cents), expected);
        }
    }
}
