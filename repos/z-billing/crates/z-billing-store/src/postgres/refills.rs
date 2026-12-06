//! Auto-refill claims: the refill columns of `accounts` (migration 0006),
//! each read and written under the account's row lock.

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use z_billing_core::UserId;

use super::ledger::{account_not_found, apply_credit, insert_ledger_row};
use super::rows::AccountRow;
use crate::error::{Result, StoreError};
use crate::guard::CreditRequest;
use crate::refill::{RefillClaim, RefillOutcome, RefillState};

/// The account row with its refill columns.
#[derive(sqlx::FromRow)]
struct RefillRow {
    #[sqlx(flatten)]
    account: AccountRow,
    auto_refill_seq: i64,
    auto_refill_claimed_at: Option<DateTime<Utc>>,
    auto_refill_amount_cents: Option<i64>,
}

/// Claim `user_id`'s refill at `now` when one is due.
pub(super) async fn claim(
    pool: &PgPool,
    user_id: &UserId,
    now: DateTime<Utc>,
) -> Result<Option<RefillClaim>> {
    const OP: &str = "claim_auto_refill";
    let mut db = pool.begin().await.map_err(StoreError::db(OP))?;
    let row =
        sqlx::query_as::<_, RefillRow>("SELECT * FROM accounts WHERE user_id = $1 FOR UPDATE")
            .bind(user_id.as_uuid())
            .fetch_optional(&mut *db)
            .await
            .map_err(StoreError::db(OP))?
            .ok_or_else(|| account_not_found(user_id))?;
    let state = RefillState {
        seq: row.auto_refill_seq,
        claimed_at: row.auto_refill_claimed_at,
        amount_cents: row.auto_refill_amount_cents,
    };
    let Some(claim) = RefillClaim::due(&row.account.into_account(), &state, now) else {
        db.rollback().await.map_err(StoreError::db(OP))?;
        return Ok(None);
    };
    sqlx::query(
        r"
        UPDATE accounts
        SET auto_refill_claimed_at = $2, auto_refill_amount_cents = $3
        WHERE user_id = $1
        ",
    )
    .bind(user_id.as_uuid())
    .bind(now)
    .bind(claim.amount_cents)
    .execute(&mut *db)
    .await
    .map_err(StoreError::db(OP))?;
    db.commit().await.map_err(StoreError::db(OP))?;
    Ok(Some(claim))
}

/// Finish `claim` with `outcome`; the new balance when it was credited.
pub(super) async fn finish(
    pool: &PgPool,
    claim: &RefillClaim,
    outcome: &RefillOutcome,
) -> Result<Option<i64>> {
    const OP: &str = "finish_auto_refill";
    outcome.check_against(claim)?;
    let mut db = pool.begin().await.map_err(StoreError::db(OP))?;
    let seq = sqlx::query_scalar::<_, i64>(
        "SELECT auto_refill_seq FROM accounts WHERE user_id = $1 FOR UPDATE",
    )
    .bind(claim.user_id.as_uuid())
    .fetch_optional(&mut *db)
    .await
    .map_err(StoreError::db(OP))?
    .ok_or_else(|| account_not_found(&claim.user_id))?;
    if seq != claim.seq {
        db.rollback().await.map_err(StoreError::db(OP))?;
        return Ok(None);
    }
    let balance = match outcome {
        RefillOutcome::Paid(tx) => {
            let balance = apply_credit(&mut db, &CreditRequest::always(tx.clone())).await?;
            insert_ledger_row(&mut db, tx, balance).await?;
            Some(balance)
        }
        RefillOutcome::Declined | RefillOutcome::Unknown => None,
    };
    release(&mut db, &claim.user_id, outcome.advances()).await?;
    db.commit().await.map_err(StoreError::db(OP))?;
    Ok(balance)
}

/// Clear the claim and, when `advance`, move to the next refill number
/// (forgetting the claimed amount).
async fn release(db: &mut PgConnection, user_id: &UserId, advance: bool) -> Result<()> {
    sqlx::query(
        r"
        UPDATE accounts
        SET auto_refill_claimed_at = NULL,
            auto_refill_seq = auto_refill_seq + CASE WHEN $2 THEN 1 ELSE 0 END,
            auto_refill_amount_cents = CASE WHEN $2 THEN NULL ELSE auto_refill_amount_cents END
        WHERE user_id = $1
        ",
    )
    .bind(user_id.as_uuid())
    .bind(advance)
    .execute(db)
    .await
    .map_err(StoreError::db("finish_auto_refill"))?;
    Ok(())
}
