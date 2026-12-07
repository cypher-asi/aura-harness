//! Reads of the ledger and the usage events.

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use z_billing_core::{CreditTransaction, TransactionId, UsageEvent, UserId};

use super::ledger::referral_exists;
use super::rows::{TransactionRow, UsageEventRow};
use crate::error::{Result, StoreError};

pub(super) async fn get_transaction(
    pool: &PgPool,
    id: &TransactionId,
) -> Result<Option<CreditTransaction>> {
    sqlx::query_as::<_, TransactionRow>("SELECT * FROM credit_transactions WHERE id = $1")
        .bind(id.to_string())
        .fetch_optional(pool)
        .await
        .map_err(StoreError::db("get_transaction"))?
        .map(TransactionRow::into_transaction)
        .transpose()
}

pub(super) async fn list_transactions(
    pool: &PgPool,
    user_id: &UserId,
    limit: usize,
    offset: usize,
) -> Result<Vec<CreditTransaction>> {
    let rows = sqlx::query_as::<_, TransactionRow>(
        r"
        SELECT * FROM credit_transactions
        WHERE user_id = $1
        ORDER BY created_at DESC, id DESC
        LIMIT $2 OFFSET $3
        ",
    )
    .bind(user_id.as_uuid())
    .bind(i64::try_from(limit).unwrap_or(i64::MAX))
    .bind(i64::try_from(offset).unwrap_or(i64::MAX))
    .fetch_all(pool)
    .await
    .map_err(StoreError::db("list_transactions_by_user"))?;
    rows.into_iter()
        .map(TransactionRow::into_transaction)
        .collect()
}

pub(super) async fn sum_monthly_allowance_since(
    pool: &PgPool,
    user_id: &UserId,
    since: DateTime<Utc>,
) -> Result<i64> {
    sqlx::query_scalar(
        r"
        SELECT COALESCE(SUM(amount_cents), 0)::BIGINT
        FROM credit_transactions
        WHERE user_id = $1
          AND transaction_type = 'monthly_allowance'
          AND created_at >= $2
        ",
    )
    .bind(user_id.as_uuid())
    .bind(since)
    .fetch_one(pool)
    .await
    .map_err(StoreError::db("sum_monthly_allowance_since"))
}

pub(super) async fn has_referral_bonus(pool: &PgPool, user_id: &UserId) -> Result<bool> {
    referral_exists(pool, user_id).await
}

pub(super) async fn get_usage_event(pool: &PgPool, event_id: &str) -> Result<Option<UsageEvent>> {
    sqlx::query_as::<_, UsageEventRow>("SELECT * FROM usage_events WHERE event_id = $1")
        .bind(event_id)
        .fetch_optional(pool)
        .await
        .map_err(StoreError::db("get_usage_event"))?
        .map(UsageEventRow::into_usage_event)
        .transpose()
}
