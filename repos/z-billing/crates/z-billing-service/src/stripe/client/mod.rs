//! Stripe API client implementation.

use reqwest::Client;
use std::collections::HashMap;
use std::time::Duration;

use super::types::{CheckoutSession, Customer, PaymentIntent, StripeErrorResponse, StripeList};

mod subscriptions;

/// Error type for Stripe operations.
#[derive(Debug, thiserror::Error)]
pub enum StripeError {
    /// HTTP request failed.
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),

    /// Stripe API returned an error.
    #[error("Stripe API error ({status}): {error_type} - {message}")]
    Api {
        /// The HTTP status Stripe answered with.
        status: u16,
        /// Error type.
        error_type: String,
        /// Error message.
        message: String,
        /// Error code.
        code: Option<String>,
    },

    /// Serialization error.
    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    /// Invalid webhook signature.
    #[error("Invalid webhook signature")]
    InvalidSignature,

    /// A valid signature on a delivery older than the tolerance: a replay.
    #[error("Webhook signature timestamp is {age_secs}s old")]
    StaleSignature {
        /// How old the signed timestamp is, in seconds.
        age_secs: i64,
    },

    /// Configuration error.
    #[error("Configuration error: {0}")]
    Configuration(String),
}

impl StripeError {
    /// Whether a payment request that failed this way may still have
    /// charged the card: no answer (a transport error or timeout), an
    /// answer that didn't decode, a 5xx, a 409 (the same idempotency key
    /// in flight), a 429, or an idempotency error. Retry such a request
    /// with the same idempotency key; never treat it as declined.
    #[must_use]
    pub fn may_have_charged(&self) -> bool {
        match self {
            Self::Http(_) | Self::Serialization(_) => true,
            Self::Api {
                status, error_type, ..
            } => {
                *status >= 500
                    || *status == 409
                    || *status == 429
                    || error_type == "idempotency_error"
            }
            Self::InvalidSignature | Self::StaleSignature { .. } | Self::Configuration(_) => false,
        }
    }
}

/// Stripe API client.
#[derive(Debug, Clone)]
pub struct StripeClient {
    client: Client,
    api_key: String,
    webhook_secret: Option<String>,
    base_url: String,
}

impl StripeClient {
    /// Stripe API base URL.
    const BASE_URL: &'static str = "https://api.stripe.com/v1";

    /// A client of the Stripe API at `base_url` (a mock, in tests).
    ///
    /// # Errors
    ///
    /// Returns an error if the HTTP client cannot be built.
    #[doc(hidden)]
    pub fn with_base_url(
        api_key: impl Into<String>,
        webhook_secret: Option<String>,
        base_url: impl Into<String>,
    ) -> Result<Self, StripeError> {
        let mut client = Self::new(api_key, webhook_secret)?;
        client.base_url = base_url.into();
        Ok(client)
    }

    /// Create a new Stripe client.
    ///
    /// # Arguments
    ///
    /// * `api_key` - Stripe secret API key (`sk_test_...` or `sk_live_...`)
    /// * `webhook_secret` - Optional webhook signing secret (whsec_...)
    ///
    /// # Errors
    ///
    /// Returns an error if the HTTP client cannot be built.
    pub fn new(
        api_key: impl Into<String>,
        webhook_secret: Option<String>,
    ) -> Result<Self, StripeError> {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| StripeError::Configuration(format!("Failed to build HTTP client: {e}")))?;

        Ok(Self {
            client,
            api_key: api_key.into(),
            webhook_secret,
            base_url: Self::BASE_URL.to_string(),
        })
    }

    /// Create a new Stripe customer.
    ///
    /// # Arguments
    ///
    /// * `user_id` - Our internal user ID (stored as metadata)
    /// * `email` - Optional customer email
    /// * `name` - Optional customer name
    pub async fn create_customer(
        &self,
        user_id: &str,
        email: Option<&str>,
        name: Option<&str>,
    ) -> Result<Customer, StripeError> {
        let mut params = HashMap::new();
        params.insert("metadata[user_id]", user_id.to_string());

        if let Some(email) = email {
            params.insert("email", email.to_string());
        }
        if let Some(name) = name {
            params.insert("name", name.to_string());
        }

        let response = self
            .client
            .post(format!("{}/customers", self.base_url))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .form(&params)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Get a customer by ID.
    pub async fn get_customer(&self, customer_id: &str) -> Result<Option<Customer>, StripeError> {
        let response = self
            .client
            .get(format!("{}/customers/{}", self.base_url, customer_id))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .send()
            .await?;

        if response.status() == reqwest::StatusCode::NOT_FOUND {
            return Ok(None);
        }

        self.handle_response(response).await.map(Some)
    }

    /// Create a Checkout session for purchasing credits.
    ///
    /// # Arguments
    ///
    /// * `customer_id` - Optional Stripe customer ID
    /// * `user_id` - Our internal user ID (`client_reference_id`)
    /// * `amount_cents` - Amount to charge in cents
    /// * `credits_amount` - Number of credits being purchased (for display)
    /// * `success_url` - URL to redirect on success
    /// * `cancel_url` - URL to redirect on cancel
    pub async fn create_checkout_session(
        &self,
        customer_id: Option<&str>,
        user_id: &str,
        amount_cents: i64,
        credits_amount: i64,
        success_url: &str,
        cancel_url: &str,
    ) -> Result<CheckoutSession, StripeError> {
        let mut params = vec![
            ("mode", "payment".to_string()),
            ("success_url", success_url.to_string()),
            ("cancel_url", cancel_url.to_string()),
            ("client_reference_id", user_id.to_string()),
            ("line_items[0][price_data][currency]", "usd".to_string()),
            (
                "line_items[0][price_data][product_data][name]",
                "Z Credits".to_string(),
            ),
            (
                "line_items[0][price_data][product_data][description]",
                format!("{credits_amount} Z Credits for Aura Swarm"),
            ),
            (
                "line_items[0][price_data][unit_amount]",
                amount_cents.to_string(),
            ),
            ("line_items[0][quantity]", "1".to_string()),
            ("metadata[user_id]", user_id.to_string()),
            ("metadata[credits_amount]", credits_amount.to_string()),
        ];

        if let Some(cid) = customer_id {
            params.push(("customer", cid.to_string()));
        }

        tracing::debug!(user_id = %user_id, amount_cents = %amount_cents, "Creating Stripe checkout session");

        let response = self
            .client
            .post(format!("{}/checkout/sessions", self.base_url))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .form(&params)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Retrieve a Checkout session by ID.
    pub async fn get_checkout_session(
        &self,
        session_id: &str,
    ) -> Result<CheckoutSession, StripeError> {
        let response = self
            .client
            .get(format!(
                "{}/checkout/sessions/{}",
                self.base_url, session_id
            ))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// List payment intents for a customer.
    ///
    /// # Arguments
    ///
    /// * `customer_id` - Stripe customer ID
    /// * `limit` - Maximum number of results (1-100)
    pub async fn list_payment_intents(
        &self,
        customer_id: &str,
        limit: Option<u32>,
    ) -> Result<StripeList<PaymentIntent>, StripeError> {
        let limit = limit.unwrap_or(10).min(100);

        let response = self
            .client
            .get(format!("{}/payment_intents", self.base_url))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .query(&[("customer", customer_id), ("limit", &limit.to_string())])
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Get a single payment intent by ID.
    pub async fn get_payment_intent(
        &self,
        payment_intent_id: &str,
    ) -> Result<PaymentIntent, StripeError> {
        let response = self
            .client
            .get(format!(
                "{}/payment_intents/{}",
                self.base_url, payment_intent_id
            ))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Create a payment intent for auto-refill using the customer's default payment method.
    ///
    /// # Arguments
    ///
    /// * `customer_id` - Stripe customer ID (must have a default payment method)
    /// * `amount_cents` - Amount to charge in cents
    /// * `idempotency_key` - Sent as `Idempotency-Key`: Stripe answers a
    ///   repeat of the key (within 24 hours) with the first answer instead
    ///   of charging again
    ///
    /// # Returns
    ///
    /// The payment intent with its status. If `status` is "succeeded", the payment
    /// completed immediately. Other statuses (like `requires_action`) indicate
    /// additional customer action is needed.
    ///
    /// # Errors
    ///
    /// When Stripe refuses the payment or can't be reached; see
    /// [`StripeError::may_have_charged`] for which errors may still have
    /// charged.
    pub async fn create_auto_refill_payment(
        &self,
        customer_id: &str,
        amount_cents: i64,
        idempotency_key: &str,
    ) -> Result<PaymentIntent, StripeError> {
        let params = [
            ("amount", amount_cents.to_string()),
            ("currency", "usd".to_string()),
            ("customer", customer_id.to_string()),
            ("confirm", "true".to_string()), // Immediately attempt to confirm
            ("off_session", "true".to_string()), // Customer not present
            ("description", "Z Credits auto-refill".to_string()),
            ("metadata[type]", "auto_refill".to_string()),
        ];

        tracing::debug!(
            customer_id = %customer_id,
            amount_cents = %amount_cents,
            "Creating auto-refill payment intent"
        );

        let response = self
            .client
            .post(format!("{}/payment_intents", self.base_url))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .header("Idempotency-Key", idempotency_key)
            .form(&params)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Verify a webhook's `Stripe-Signature` header against the raw body,
    /// at `now` (Unix seconds). See [`verify_stripe_signature`].
    ///
    /// # Errors
    ///
    /// When no webhook secret is configured or the signature doesn't
    /// verify.
    pub fn verify_webhook_signature(
        &self,
        payload: &str,
        signature: &str,
        now: i64,
    ) -> Result<(), StripeError> {
        let secret = self
            .webhook_secret
            .as_deref()
            .ok_or_else(|| StripeError::Configuration("Webhook secret not configured".into()))?;
        verify_stripe_signature(secret, payload, signature, now)
    }

    /// Handle API response and convert errors.
    async fn handle_response<T: serde::de::DeserializeOwned>(
        &self,
        response: reqwest::Response,
    ) -> Result<T, StripeError> {
        let status = response.status();

        if status.is_success() {
            return Ok(response.json().await?);
        }

        // Try to parse error response
        let error_body: Result<StripeErrorResponse, _> = response.json().await;

        match error_body {
            Ok(stripe_error) => Err(StripeError::Api {
                status: status.as_u16(),
                error_type: stripe_error.error.error_type,
                message: stripe_error.error.message,
                code: stripe_error.error.code,
            }),
            Err(_) => Err(StripeError::Api {
                status: status.as_u16(),
                error_type: "unknown".to_string(),
                message: format!("HTTP {status}"),
                code: None,
            }),
        }
    }
}

/// How old a webhook's signed timestamp may be, in seconds: Stripe's own
/// libraries default to five minutes. Older deliveries are replays.
pub const SIGNATURE_TOLERANCE_SECS: i64 = 300;

/// Verify a `Stripe-Signature` header (`t=<unix>,v1=<hex>,...`) for
/// `payload` under `secret` at `now`: one `v1` signature must be the
/// HMAC-SHA256 of `"{t}.{payload}"`, and `t` no more than
/// [`SIGNATURE_TOLERANCE_SECS`] old.
///
/// # Errors
///
/// [`StripeError::InvalidSignature`] for a malformed header or no matching
/// signature, [`StripeError::StaleSignature`] for an old timestamp.
pub fn verify_stripe_signature(
    secret: &str,
    payload: &str,
    header: &str,
    now: i64,
) -> Result<(), StripeError> {
    let mut timestamp: Option<&str> = None;
    let mut signatures: Vec<&str> = Vec::new();
    for part in header.split(',') {
        match part.trim().split_once('=') {
            Some(("t", ts)) => timestamp = Some(ts),
            Some(("v1", sig)) => signatures.push(sig),
            _ => {}
        }
    }
    let timestamp = timestamp.ok_or(StripeError::InvalidSignature)?;
    let signed_at: i64 = timestamp
        .parse()
        .map_err(|_| StripeError::InvalidSignature)?;
    let signed_payload = format!("{timestamp}.{payload}");
    let valid = signatures.iter().any(|sig| {
        hex::decode(sig).is_ok_and(|bytes| verify_hmac_sha256(secret, &signed_payload, &bytes))
    });
    if !valid {
        return Err(StripeError::InvalidSignature);
    }
    let age_secs = now.saturating_sub(signed_at);
    if age_secs > SIGNATURE_TOLERANCE_SECS {
        return Err(StripeError::StaleSignature { age_secs });
    }
    Ok(())
}

use crate::crypto::verify_hmac_sha256;

#[cfg(test)]
mod tests;
