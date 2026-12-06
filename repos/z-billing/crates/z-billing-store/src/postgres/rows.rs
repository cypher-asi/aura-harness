//! Row types for sqlx mapping.

use z_billing_core::{Account, CreditTransaction, TransactionId, UsageEvent, UserId};

#[derive(sqlx::FromRow)]
pub(super) struct AccountRow {
    user_id: uuid::Uuid,
    balance_cents: i64,
    lifetime_purchased_cents: i64,
    lifetime_granted_cents: i64,
    lifetime_used_cents: i64,
    subscription: Option<serde_json::Value>,
    auto_refill: Option<serde_json::Value>,
    lago_customer_id: Option<String>,
    stripe_customer_id: Option<String>,
    is_zero_pro: bool,
    referred_by: Option<String>,
    signup_grant_at: Option<chrono::DateTime<chrono::Utc>>,
    last_daily_grant_at: Option<chrono::DateTime<chrono::Utc>>,
    last_monthly_grant_at: Option<chrono::DateTime<chrono::Utc>>,
    created_at: chrono::DateTime<chrono::Utc>,
    updated_at: chrono::DateTime<chrono::Utc>,
}

impl AccountRow {
    pub(super) fn into_account(self) -> Account {
        Account {
            user_id: UserId::from_uuid(self.user_id),
            balance_cents: self.balance_cents,
            lifetime_purchased_cents: self.lifetime_purchased_cents,
            lifetime_granted_cents: self.lifetime_granted_cents,
            lifetime_used_cents: self.lifetime_used_cents,
            subscription: self
                .subscription
                .and_then(|v| serde_json::from_value(v).ok()),
            auto_refill: self
                .auto_refill
                .and_then(|v| serde_json::from_value(v).ok()),
            lago_customer_id: self.lago_customer_id,
            stripe_customer_id: self.stripe_customer_id,
            is_zero_pro: self.is_zero_pro,
            referred_by: self.referred_by,
            signup_grant_at: self.signup_grant_at,
            last_daily_grant_at: self.last_daily_grant_at,
            last_monthly_grant_at: self.last_monthly_grant_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct TransactionRow {
    id: String,
    user_id: uuid::Uuid,
    amount_cents: i64,
    transaction_type: String,
    balance_after_cents: i64,
    description: String,
    metadata: serde_json::Value,
    created_at: chrono::DateTime<chrono::Utc>,
}

impl TransactionRow {
    pub(super) fn into_transaction(self) -> CreditTransaction {
        CreditTransaction {
            id: self
                .id
                .parse::<TransactionId>()
                .unwrap_or_else(|_| TransactionId::generate()),
            user_id: UserId::from_uuid(self.user_id),
            amount_cents: self.amount_cents,
            transaction_type: serde_json::from_str(&format!("\"{}\"", self.transaction_type))
                .unwrap_or(z_billing_core::TransactionType::Purchase),
            balance_after_cents: self.balance_after_cents,
            description: self.description,
            metadata: self.metadata,
            created_at: self.created_at,
        }
    }
}

#[derive(sqlx::FromRow)]
pub(super) struct UsageEventRow {
    event_id: String,
    user_id: uuid::Uuid,
    agent_id: Option<uuid::Uuid>,
    source: serde_json::Value,
    metric: serde_json::Value,
    quantity: f64,
    cost_cents: i64,
    event_timestamp: chrono::DateTime<chrono::Utc>,
    metadata: serde_json::Value,
}

impl UsageEventRow {
    pub(super) fn into_usage_event(self) -> UsageEvent {
        UsageEvent {
            event_id: self.event_id,
            user_id: UserId::from_uuid(self.user_id),
            agent_id: self.agent_id.map(z_billing_core::AgentId::from_uuid),
            source: serde_json::from_value(self.source)
                .unwrap_or(z_billing_core::UsageSource::Custom("unknown".to_string())),
            metric: serde_json::from_value(self.metric).unwrap_or(
                z_billing_core::UsageMetric::ApiCalls {
                    endpoint: "unknown".to_string(),
                },
            ),
            quantity: self.quantity,
            cost_cents: self.cost_cents,
            timestamp: self.event_timestamp,
            metadata: self.metadata,
        }
    }
}
