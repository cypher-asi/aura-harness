//! Stripe subscriptions: checkout, the customer portal, inline
//! subscriptions and cancellation.

use super::super::types::CheckoutSession;
use super::{StripeClient, StripeError};

impl StripeClient {
    /// Create a Checkout session for subscribing to a tier plan.
    ///
    /// # Arguments
    ///
    /// * `customer_id` - Optional Stripe customer ID
    /// * `user_id` - Our internal user ID (`client_reference_id`)
    /// * `price_id` - Stripe Price ID for the recurring subscription
    /// * `success_url` - URL to redirect on success
    /// * `cancel_url` - URL to redirect on cancel
    pub async fn create_subscription_checkout(
        &self,
        customer_id: Option<&str>,
        user_id: &str,
        price_id: &str,
        success_url: &str,
        cancel_url: &str,
    ) -> Result<CheckoutSession, StripeError> {
        let mut params = vec![
            ("mode", "subscription".to_string()),
            ("success_url", success_url.to_string()),
            ("cancel_url", cancel_url.to_string()),
            ("client_reference_id", user_id.to_string()),
            ("line_items[0][price]", price_id.to_string()),
            ("line_items[0][quantity]", "1".to_string()),
            ("metadata[user_id]", user_id.to_string()),
            ("subscription_data[metadata][user_id]", user_id.to_string()),
        ];

        if let Some(cid) = customer_id {
            params.push(("customer", cid.to_string()));
        }
        // In subscription mode, Stripe automatically creates a customer
        // if none is provided — `customer_creation` is only valid in
        // `payment` mode.

        tracing::debug!(
            user_id = %user_id,
            price_id = %price_id,
            "Creating Stripe subscription checkout session"
        );

        let response = self
            .client
            .post(format!("{}/checkout/sessions", Self::BASE_URL))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .form(&params)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Create a Stripe Customer Portal session for managing subscriptions.
    ///
    /// # Arguments
    ///
    /// * `customer_id` - Stripe customer ID
    /// * `return_url` - URL to return to after portal session
    pub async fn create_portal_session(
        &self,
        customer_id: &str,
        return_url: &str,
    ) -> Result<serde_json::Value, StripeError> {
        let params = [
            ("customer", customer_id.to_string()),
            ("return_url", return_url.to_string()),
        ];

        let response = self
            .client
            .post(format!("{}/billing_portal/sessions", Self::BASE_URL))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .form(&params)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Attach a payment method to a customer and set as default.
    pub async fn attach_payment_method(
        &self,
        payment_method_id: &str,
        customer_id: &str,
    ) -> Result<serde_json::Value, StripeError> {
        // Attach payment method to customer
        let params = [("customer", customer_id.to_string())];
        let attach_resp = self
            .client
            .post(format!(
                "{}/payment_methods/{}/attach",
                Self::BASE_URL,
                payment_method_id
            ))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .form(&params)
            .send()
            .await?;
        let _: serde_json::Value = self.handle_response(attach_resp).await?;

        // Set as default payment method
        let params = [(
            "invoice_settings[default_payment_method]",
            payment_method_id.to_string(),
        )];
        let response = self
            .client
            .post(format!("{}/customers/{}", Self::BASE_URL, customer_id))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .form(&params)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Create a subscription with an inline payment method (for zos card form flow).
    ///
    /// Uses `expand[]=latest_invoice.payment_intent` to get the `client_secret`
    /// directly from the response without polling.
    pub async fn create_inline_subscription(
        &self,
        customer_id: &str,
        price_id: &str,
        payment_method_id: &str,
        user_id: &str,
    ) -> Result<serde_json::Value, StripeError> {
        let params = vec![
            ("customer", customer_id.to_string()),
            ("items[0][price]", price_id.to_string()),
            ("default_payment_method", payment_method_id.to_string()),
            ("payment_behavior", "default_incomplete".to_string()),
            (
                "payment_settings[payment_method_types][]",
                "card".to_string(),
            ),
            (
                "payment_settings[save_default_payment_method]",
                "on_subscription".to_string(),
            ),
            ("metadata[user_id]", user_id.to_string()),
            ("expand[]", "latest_invoice.payment_intent".to_string()),
        ];

        tracing::debug!(
            user_id = %user_id,
            price_id = %price_id,
            "Creating inline subscription"
        );

        let response = self
            .client
            .post(format!("{}/subscriptions", Self::BASE_URL))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .form(&params)
            .send()
            .await?;

        self.handle_response(response).await
    }

    /// Cancel a subscription at the end of the billing period.
    pub async fn cancel_subscription_at_period_end(
        &self,
        subscription_id: &str,
    ) -> Result<serde_json::Value, StripeError> {
        let params = [("cancel_at_period_end", "true".to_string())];

        let response = self
            .client
            .post(format!(
                "{}/subscriptions/{}",
                Self::BASE_URL,
                subscription_id
            ))
            .basic_auth(&self.api_key, Option::<&str>::None)
            .form(&params)
            .send()
            .await?;

        self.handle_response(response).await
    }
}
