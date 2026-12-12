//! The serde mirrors of zpay's user JSON, as the gateway's
//! `/v1/billing/*` routes pass it through unchanged. Fields zpay
//! added later default, so an older zpay still reads.

use serde::Deserialize;

/// `GET /v1/billing/account` (zpay `GET /v1/accounts/me`).
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct AccountWire {
    pub(crate) balance_cents: i64,
    #[serde(default)]
    pub(crate) lifetime_purchased_cents: i64,
    #[serde(default)]
    pub(crate) lifetime_granted_cents: i64,
    #[serde(default)]
    pub(crate) lifetime_used_cents: i64,
    #[serde(default)]
    pub(crate) auto_refill_enabled: bool,
}

/// `GET /v1/billing/subscription` (zpay `GET /v1/subscriptions/me`).
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct SubscriptionWire {
    pub(crate) plan: String,
    #[serde(default)]
    pub(crate) is_subscribed: bool,
    #[serde(default)]
    pub(crate) monthly_credits: i64,
    #[serde(default)]
    pub(crate) monthly_price_cents: Option<i64>,
    #[serde(default)]
    pub(crate) status: Option<String>,
    #[serde(default)]
    pub(crate) current_period_start: Option<String>,
    #[serde(default)]
    pub(crate) current_period_end: Option<String>,
}

/// `GET /v1/billing/transactions` (zpay `GET /v1/credits/transactions`).
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct TransactionsWire {
    pub(crate) transactions: Vec<TransactionWire>,
    #[serde(default)]
    pub(crate) has_more: bool,
}

/// One credit transaction.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct TransactionWire {
    pub(crate) id: String,
    pub(crate) amount_cents: i64,
    pub(crate) transaction_type: String,
    #[serde(default)]
    pub(crate) balance_after_cents: i64,
    #[serde(default)]
    pub(crate) description: String,
    #[serde(default)]
    pub(crate) created_at: String,
}

/// `GET /v1/billing/payments` (zpay `GET /v1/payments`).
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct PaymentsWire {
    pub(crate) payments: Vec<PaymentWire>,
    #[serde(default)]
    pub(crate) has_more: bool,
}

/// One Stripe payment.
#[derive(Debug, Clone, Default, Deserialize)]
pub(crate) struct PaymentWire {
    pub(crate) id: String,
    pub(crate) amount_cents: i64,
    #[serde(default)]
    pub(crate) currency: String,
    #[serde(default)]
    pub(crate) status: String,
    #[serde(default)]
    pub(crate) description: Option<String>,
    #[serde(default)]
    pub(crate) created_at: String,
}

/// A Stripe page's link: checkout's and the portal's answer.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct LinkWire {
    pub(crate) url: String,
}

/// The error body zpay and the gateway both answer with:
/// `{"error": {"code": ..., "message": ...}}`.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ErrorWire {
    pub(crate) error: ErrorBody,
}

/// What an error body says.
#[derive(Debug, Clone, Deserialize)]
pub(crate) struct ErrorBody {
    #[serde(default)]
    pub(crate) message: String,
}
