//! Row types for sqlx mapping, and the JSON column encoding.

use chrono::{DateTime, Utc};
use serde::de::DeserializeOwned;
use serde::Serialize;
use z_billing_core::{Account, AgentId, CreditTransaction, TransactionId, UsageEvent, UserId};

use crate::error::{Result, StoreError};

/// Encode an optional value for a nullable JSONB column: `None` is SQL
/// `NULL`, not JSON `null`.
pub(super) fn json_column<T: Serialize>(value: Option<&T>) -> Result<Option<serde_json::Value>> {
    value.map(json_value).transpose()
}

/// Encode a value for a JSONB column.
pub(super) fn json_value<T: Serialize>(value: &T) -> Result<serde_json::Value> {
    serde_json::to_value(value).map_err(|e| StoreError::Serialization(e.to_string()))
}

/// Decode a nullable JSONB column. SQL `NULL` and JSON `null` (which
/// older rows hold) are both `None`. A value that no longer decodes is
/// logged and read as `None`, as it always was, so one bad column doesn't
/// lock its user out of billing.
fn optional_json<T: DeserializeOwned>(
    value: Option<serde_json::Value>,
    column: &'static str,
    user_id: &uuid::Uuid,
) -> Option<T> {
    let value = value.filter(|v| !v.is_null())?;
    match serde_json::from_value(value) {
        Ok(decoded) => Some(decoded),
        Err(error) => {
            tracing::warn!(%user_id, column, %error, "Stored JSON column doesn't decode; read as empty");
            None
        }
    }
}

fn decode<T: DeserializeOwned>(value: serde_json::Value, what: &str) -> Result<T> {
    serde_json::from_value(value).map_err(|e| StoreError::Serialization(format!("{what}: {e}")))
}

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
    signup_grant_at: Option<DateTime<Utc>>,
    last_daily_grant_at: Option<DateTime<Utc>>,
    last_monthly_grant_at: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl AccountRow {
    pub(super) fn into_account(self) -> Account {
        Account {
            subscription: optional_json(self.subscription, "subscription", &self.user_id),
            auto_refill: optional_json(self.auto_refill, "auto_refill", &self.user_id),
            user_id: UserId::from_uuid(self.user_id),
            balance_cents: self.balance_cents,
            lifetime_purchased_cents: self.lifetime_purchased_cents,
            lifetime_granted_cents: self.lifetime_granted_cents,
            lifetime_used_cents: self.lifetime_used_cents,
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
    created_at: DateTime<Utc>,
}

impl TransactionRow {
    pub(super) fn into_transaction(self) -> Result<CreditTransaction> {
        let id = self
            .id
            .parse::<TransactionId>()
            .map_err(|e| StoreError::Serialization(format!("transaction id {}: {e}", self.id)))?;
        let transaction_type = self
            .transaction_type
            .parse()
            .map_err(|e| StoreError::Serialization(format!("transaction {id}: {e}")))?;
        Ok(CreditTransaction {
            id,
            user_id: UserId::from_uuid(self.user_id),
            amount_cents: self.amount_cents,
            transaction_type,
            balance_after_cents: self.balance_after_cents,
            description: self.description,
            metadata: self.metadata,
            created_at: self.created_at,
        })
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
    event_timestamp: DateTime<Utc>,
    metadata: serde_json::Value,
}

impl UsageEventRow {
    pub(super) fn into_usage_event(self) -> Result<UsageEvent> {
        let what = format!("usage event {}", self.event_id);
        Ok(UsageEvent {
            source: decode(self.source, &what)?,
            metric: decode(self.metric, &what)?,
            event_id: self.event_id,
            user_id: UserId::from_uuid(self.user_id),
            agent_id: self.agent_id.map(AgentId::from_uuid),
            quantity: self.quantity,
            cost_cents: self.cost_cents,
            timestamp: self.event_timestamp,
            metadata: self.metadata,
        })
    }
}
