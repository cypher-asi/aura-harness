//! The two writes that move a balance, each in one database transaction:
//! recording usage and adding credits.

use z_billing_core::{CreditTransaction, UsageEvent, UserId};

use super::PgStore;
use crate::error::{Result, StoreError};

impl PgStore {
    /// [`crate::Store::process_usage`]: record the usage event and its
    /// debit and update the balance atomically.
    #[allow(
        clippy::too_many_lines,
        reason = "one database transaction, kept whole"
    )]
    pub(super) fn process_usage_atomically(
        &self,
        event: &UsageEvent,
        transaction: &CreditTransaction,
    ) -> Result<i64> {
        let pool = self.pool.clone();
        let event = event.clone();
        let tx = transaction.clone();
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                // Use a database transaction for atomicity
                let mut db_tx = pool
                    .begin()
                    .await
                    .map_err(|e| StoreError::Database(e.to_string()))?;

                // Check idempotency
                let exists = sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM usage_events WHERE event_id = $1)",
                )
                .bind(&event.event_id)
                .fetch_one(&mut *db_tx)
                .await
                .map_err(|e| StoreError::Database(e.to_string()))?;

                if exists {
                    return Err(StoreError::DuplicateEvent {
                        event_id: event.event_id.clone(),
                    });
                }

                // Lock and check balance
                let balance = sqlx::query_scalar::<_, i64>(
                    "SELECT balance_cents FROM accounts WHERE user_id = $1 FOR UPDATE",
                )
                .bind(event.user_id.as_uuid())
                .fetch_optional(&mut *db_tx)
                .await
                .map_err(|e| StoreError::Database(e.to_string()))?
                .ok_or(StoreError::NotFound {
                    entity: "account",
                    id: event.user_id.to_string(),
                })?;

                if balance < event.cost_cents {
                    return Err(StoreError::InsufficientCredits {
                        balance,
                        required: event.cost_cents,
                    });
                }

                // Deduct credits
                let new_balance = sqlx::query_scalar::<_, i64>(
                    r"
                    UPDATE accounts
                    SET balance_cents = balance_cents - $2,
                        lifetime_used_cents = lifetime_used_cents + $2,
                        updated_at = NOW()
                    WHERE user_id = $1
                    RETURNING balance_cents
                    ",
                )
                .bind(event.user_id.as_uuid())
                .bind(event.cost_cents)
                .fetch_one(&mut *db_tx)
                .await
                .map_err(|e| StoreError::Database(e.to_string()))?;

                // Record transaction
                sqlx::query(
                    r"
                    INSERT INTO credit_transactions (id, user_id, amount_cents, transaction_type,
                        balance_after_cents, description, metadata, created_at)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                    ",
                )
                .bind(tx.id.to_string())
                .bind(tx.user_id.as_uuid())
                .bind(tx.amount_cents)
                .bind(
                    serde_json::to_string(&tx.transaction_type)
                        .unwrap_or_default()
                        .trim_matches('"'),
                )
                .bind(new_balance)
                .bind(&tx.description)
                .bind(&tx.metadata)
                .bind(tx.created_at)
                .execute(&mut *db_tx)
                .await
                .map_err(|e| StoreError::Database(e.to_string()))?;

                // Record usage event
                sqlx::query(
                    r"
                    INSERT INTO usage_events (event_id, user_id, agent_id, source, metric,
                        quantity, cost_cents, event_timestamp, metadata)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
                    ",
                )
                .bind(&event.event_id)
                .bind(event.user_id.as_uuid())
                .bind(event.agent_id.map(|a| *a.as_uuid()))
                .bind(serde_json::to_value(&event.source).unwrap_or_default())
                .bind(serde_json::to_value(&event.metric).unwrap_or_default())
                .bind(event.quantity)
                .bind(event.cost_cents)
                .bind(event.timestamp)
                .bind(&event.metadata)
                .execute(&mut *db_tx)
                .await
                .map_err(|e| StoreError::Database(e.to_string()))?;

                db_tx
                    .commit()
                    .await
                    .map_err(|e| StoreError::Database(e.to_string()))?;

                Ok(new_balance)
            })
        })
    }

    /// [`crate::Store::add_credits`]: record the credit and update the
    /// balance atomically.
    pub(super) fn add_credits_atomically(
        &self,
        user_id: &UserId,
        amount_cents: i64,
        transaction: &CreditTransaction,
    ) -> Result<i64> {
        let pool = self.pool.clone();
        let user_id = *user_id;
        let tx = transaction.clone();
        tokio::task::block_in_place(|| {
            tokio::runtime::Handle::current().block_on(async {
                let mut db_tx = pool
                    .begin()
                    .await
                    .map_err(|e| StoreError::Database(e.to_string()))?;

                // Add credits
                let new_balance = sqlx::query_scalar::<_, i64>(
                    r"
                    UPDATE accounts
                    SET balance_cents = balance_cents + $2,
                        lifetime_purchased_cents = lifetime_purchased_cents + $2,
                        updated_at = NOW()
                    WHERE user_id = $1
                    RETURNING balance_cents
                    ",
                )
                .bind(user_id.as_uuid())
                .bind(amount_cents)
                .fetch_optional(&mut *db_tx)
                .await
                .map_err(|e| StoreError::Database(e.to_string()))?
                .ok_or(StoreError::NotFound {
                    entity: "account",
                    id: user_id.to_string(),
                })?;

                // Record transaction
                sqlx::query(
                    r"
                    INSERT INTO credit_transactions (id, user_id, amount_cents, transaction_type,
                        balance_after_cents, description, metadata, created_at)
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
                    ",
                )
                .bind(tx.id.to_string())
                .bind(tx.user_id.as_uuid())
                .bind(tx.amount_cents)
                .bind(
                    serde_json::to_string(&tx.transaction_type)
                        .unwrap_or_default()
                        .trim_matches('"'),
                )
                .bind(new_balance)
                .bind(&tx.description)
                .bind(&tx.metadata)
                .bind(tx.created_at)
                .execute(&mut *db_tx)
                .await
                .map_err(|e| StoreError::Database(e.to_string()))?;

                db_tx
                    .commit()
                    .await
                    .map_err(|e| StoreError::Database(e.to_string()))?;

                Ok(new_balance)
            })
        })
    }
}
