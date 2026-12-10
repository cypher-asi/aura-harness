//! The two writes that move a balance, each in one database transaction
//! that locks the account row before it decides anything: a usage debit
//! and a (guarded) credit.

use chrono::Utc;
use sqlx::{PgConnection, PgExecutor, PgPool};
use z_billing_core::{CreditTransaction, UsageEvent, UserId};

use super::rows::json_value;
use crate::error::{Result, StoreError};
use crate::guard::{CreditRequest, GrantState};

/// Record a usage event and debit its cost.
///
/// The event row goes in first with `ON CONFLICT DO NOTHING`: a concurrent
/// duplicate waits on the first one's uncommitted row and then writes
/// nothing, which is reported as `DuplicateEvent`. Any later failure
/// (no account, too few credits) rolls the event row back with the rest.
pub(super) async fn process_usage(
    pool: &PgPool,
    event: &UsageEvent,
    transaction: &CreditTransaction,
) -> Result<i64> {
    const OP: &str = "process_usage";
    if event.cost_cents < 0 {
        return Err(StoreError::InvalidAmount {
            operation: OP,
            amount_cents: event.cost_cents,
        });
    }
    let mut db = pool.begin().await.map_err(StoreError::db(OP))?;
    if !insert_usage_event(&mut db, event).await? {
        return Err(StoreError::DuplicateEvent {
            event_id: event.event_id.clone(),
        });
    }
    let balance = lock_balance(&mut db, &event.user_id).await?;
    if balance < event.cost_cents {
        return Err(StoreError::InsufficientCredits {
            balance,
            required: event.cost_cents,
        });
    }
    let new_balance = debit(&mut db, &event.user_id, event.cost_cents).await?;
    insert_ledger_row(&mut db, transaction, new_balance).await?;
    db.commit().await.map_err(StoreError::db(OP))?;
    Ok(new_balance)
}

/// Credit an account if the request's guard allows it.
pub(super) async fn credit(pool: &PgPool, request: &CreditRequest) -> Result<Option<i64>> {
    const OP: &str = "credit";
    let tx = &request.transaction;
    if tx.amount_cents <= 0 {
        return Err(StoreError::InvalidAmount {
            operation: OP,
            amount_cents: tx.amount_cents,
        });
    }
    let mut db = pool.begin().await.map_err(StoreError::db(OP))?;
    let lookup = request.guard.needs_referral_lookup();
    let state = lock_grant_state(&mut db, &tx.user_id, lookup).await?;
    if !request.guard.allows(&state) {
        db.rollback().await.map_err(StoreError::db(OP))?;
        return Ok(None);
    }
    let new_balance = apply_credit(&mut db, request).await?;
    insert_ledger_row(&mut db, tx, new_balance).await?;
    db.commit().await.map_err(StoreError::db(OP))?;
    Ok(Some(new_balance))
}

/// Insert the usage event unless its ID exists; returns whether it did.
async fn insert_usage_event(db: &mut PgConnection, event: &UsageEvent) -> Result<bool> {
    let inserted = sqlx::query(
        r"
        INSERT INTO usage_events (event_id, user_id, agent_id, source, metric,
            quantity, cost_cents, event_timestamp, metadata)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
        ON CONFLICT (event_id) DO NOTHING
        ",
    )
    .bind(&event.event_id)
    .bind(event.user_id.as_uuid())
    .bind(event.agent_id.map(|a| *a.as_uuid()))
    .bind(json_value(&event.source)?)
    .bind(json_value(&event.metric)?)
    .bind(event.quantity)
    .bind(event.cost_cents)
    .bind(event.timestamp)
    .bind(&event.metadata)
    .execute(db)
    .await
    .map_err(StoreError::db("process_usage"))?;
    Ok(inserted.rows_affected() == 1)
}

pub(super) fn account_not_found(user_id: &UserId) -> StoreError {
    StoreError::NotFound {
        entity: "account",
        id: user_id.to_string(),
    }
}

/// Lock the account row and read its balance.
async fn lock_balance(db: &mut PgConnection, user_id: &UserId) -> Result<i64> {
    sqlx::query_scalar::<_, i64>("SELECT balance_cents FROM accounts WHERE user_id = $1 FOR UPDATE")
        .bind(user_id.as_uuid())
        .fetch_optional(db)
        .await
        .map_err(StoreError::db("process_usage"))?
        .ok_or_else(|| account_not_found(user_id))
}

async fn debit(db: &mut PgConnection, user_id: &UserId, cost_cents: i64) -> Result<i64> {
    sqlx::query_scalar::<_, i64>(
        r"
        UPDATE accounts
        SET balance_cents = balance_cents - $2,
            lifetime_used_cents = lifetime_used_cents + $2,
            updated_at = NOW()
        WHERE user_id = $1
        RETURNING balance_cents
        ",
    )
    .bind(user_id.as_uuid())
    .bind(cost_cents)
    .fetch_one(db)
    .await
    .map_err(StoreError::db("process_usage"))
}

type Stamp = Option<chrono::DateTime<Utc>>;

/// Lock the account row and read what a guard decides on.
async fn lock_grant_state(
    db: &mut PgConnection,
    user_id: &UserId,
    with_referral_lookup: bool,
) -> Result<GrantState> {
    let (signup_grant_at, last_daily_grant_at, last_monthly_grant_at) =
        sqlx::query_as::<_, (Stamp, Stamp, Stamp)>(
            r"
            SELECT signup_grant_at, last_daily_grant_at, last_monthly_grant_at
            FROM accounts WHERE user_id = $1 FOR UPDATE
            ",
        )
        .bind(user_id.as_uuid())
        .fetch_optional(&mut *db)
        .await
        .map_err(StoreError::db("credit"))?
        .ok_or_else(|| account_not_found(user_id))?;
    let referral_bonuses = if with_referral_lookup {
        referral_count(&mut *db, user_id).await?
    } else {
        0
    };
    Ok(GrantState {
        signup_grant_at,
        last_daily_grant_at,
        last_monthly_grant_at,
        referral_bonuses,
    })
}

/// How many `referral_bonus` ledger rows the user has.
async fn referral_count(db: &mut PgConnection, user_id: &UserId) -> Result<i64> {
    sqlx::query_scalar::<_, i64>(
        r"
        SELECT COUNT(*) FROM credit_transactions
        WHERE user_id = $1 AND transaction_type = 'referral_bonus'
        ",
    )
    .bind(user_id.as_uuid())
    .fetch_one(db)
    .await
    .map_err(StoreError::db("credit"))
}

/// Whether the user has a `referral_bonus` ledger row.
pub(super) async fn referral_exists<'e>(db: impl PgExecutor<'e>, user_id: &UserId) -> Result<bool> {
    sqlx::query_scalar::<_, bool>(
        r"
        SELECT EXISTS(
            SELECT 1 FROM credit_transactions
            WHERE user_id = $1 AND transaction_type = 'referral_bonus'
        )
        ",
    )
    .bind(user_id.as_uuid())
    .fetch_one(db)
    .await
    .map_err(StoreError::db("has_referral_bonus"))
}

/// Add the credit to the balance and its lifetime counter, and set the
/// guard's stamp. Returns the new balance.
pub(super) async fn apply_credit(db: &mut PgConnection, request: &CreditRequest) -> Result<i64> {
    let (purchased, granted) = request.lifetime_split();
    let stamps = request.guard.stamps(Utc::now());
    sqlx::query_scalar::<_, i64>(
        r"
        UPDATE accounts
        SET balance_cents = balance_cents + $2,
            lifetime_purchased_cents = lifetime_purchased_cents + $3,
            lifetime_granted_cents = lifetime_granted_cents + $4,
            signup_grant_at = COALESCE($5, signup_grant_at),
            last_daily_grant_at = COALESCE($6, last_daily_grant_at),
            last_monthly_grant_at = COALESCE($7, last_monthly_grant_at),
            updated_at = NOW()
        WHERE user_id = $1
        RETURNING balance_cents
        ",
    )
    .bind(request.transaction.user_id.as_uuid())
    .bind(request.transaction.amount_cents)
    .bind(purchased)
    .bind(granted)
    .bind(stamps.signup_grant_at)
    .bind(stamps.last_daily_grant_at)
    .bind(stamps.last_monthly_grant_at)
    .fetch_one(db)
    .await
    .map_err(StoreError::db("credit"))
}

/// Write the ledger row with the balance the write produced.
pub(super) async fn insert_ledger_row(
    db: &mut PgConnection,
    tx: &CreditTransaction,
    balance_after_cents: i64,
) -> Result<()> {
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
    .bind(tx.transaction_type.as_str())
    .bind(balance_after_cents)
    .bind(&tx.description)
    .bind(&tx.metadata)
    .bind(tx.created_at)
    .execute(db)
    .await
    .map_err(StoreError::db("insert_ledger_row"))?;
    Ok(())
}
