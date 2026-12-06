//! The `accounts` table.

use sqlx::{PgConnection, PgPool};
use z_billing_core::{Account, UserId};

use super::rows::{json_column, AccountRow};
use crate::error::{Result, StoreError};

/// Insert every column of an account; the caller adds the `ON CONFLICT`.
const INSERT_ACCOUNT: &str = r"
    INSERT INTO accounts (user_id, balance_cents, lifetime_purchased_cents,
        lifetime_granted_cents, lifetime_used_cents, subscription, auto_refill,
        lago_customer_id, stripe_customer_id, is_zero_pro, referred_by,
        signup_grant_at, last_daily_grant_at, last_monthly_grant_at,
        created_at, updated_at)
    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)";

/// On an existing account, `put` writes the profile fields only: money,
/// counters and grant stamps move through `ledger.rs` alone.
const UPDATE_PROFILE: &str = r"
    ON CONFLICT (user_id) DO UPDATE SET
        subscription = EXCLUDED.subscription,
        auto_refill = EXCLUDED.auto_refill,
        lago_customer_id = EXCLUDED.lago_customer_id,
        stripe_customer_id = EXCLUDED.stripe_customer_id,
        is_zero_pro = EXCLUDED.is_zero_pro,
        referred_by = EXCLUDED.referred_by,
        updated_at = EXCLUDED.updated_at";

/// Run `INSERT_ACCOUNT` with `on_conflict`; returns the rows written.
async fn insert(
    pool: &PgPool,
    account: &Account,
    on_conflict: &str,
    op: &'static str,
) -> Result<u64> {
    let sql = format!("{INSERT_ACCOUNT} {on_conflict}");
    let result = sqlx::query(&sql)
        .bind(account.user_id.as_uuid())
        .bind(account.balance_cents)
        .bind(account.lifetime_purchased_cents)
        .bind(account.lifetime_granted_cents)
        .bind(account.lifetime_used_cents)
        .bind(json_column(account.subscription.as_ref())?)
        .bind(json_column(account.auto_refill.as_ref())?)
        .bind(&account.lago_customer_id)
        .bind(&account.stripe_customer_id)
        .bind(account.is_zero_pro)
        .bind(&account.referred_by)
        .bind(account.signup_grant_at)
        .bind(account.last_daily_grant_at)
        .bind(account.last_monthly_grant_at)
        .bind(account.created_at)
        .bind(account.updated_at)
        .execute(pool)
        .await
        .map_err(StoreError::db(op))?;
    Ok(result.rows_affected())
}

pub(super) async fn create(pool: &PgPool, account: &Account) -> Result<bool> {
    let written = insert(
        pool,
        account,
        "ON CONFLICT (user_id) DO NOTHING",
        "create_account",
    )
    .await?;
    Ok(written == 1)
}

pub(super) async fn put(pool: &PgPool, account: &Account) -> Result<()> {
    insert(pool, account, UPDATE_PROFILE, "put_account").await?;
    Ok(())
}

/// Run `edit` on the locked row and write back its profile columns only;
/// returns the row as written.
pub(super) async fn edit(
    pool: &PgPool,
    user_id: &UserId,
    edit: &(dyn for<'a> Fn(&'a mut Account) + Send + Sync),
) -> Result<Account> {
    const OP: &str = "edit_account";
    let mut db = pool.begin().await.map_err(StoreError::db(OP))?;
    let mut account =
        sqlx::query_as::<_, AccountRow>("SELECT * FROM accounts WHERE user_id = $1 FOR UPDATE")
            .bind(user_id.as_uuid())
            .fetch_optional(&mut *db)
            .await
            .map_err(StoreError::db(OP))?
            .ok_or_else(|| StoreError::NotFound {
                entity: "account",
                id: user_id.to_string(),
            })?
            .into_account();
    edit(&mut account);
    let row = write_profile(&mut db, user_id, &account).await?;
    db.commit().await.map_err(StoreError::db(OP))?;
    Ok(row.into_account())
}

/// Write the profile columns of `account` to `user_id`'s row.
async fn write_profile(
    db: &mut PgConnection,
    user_id: &UserId,
    account: &Account,
) -> Result<AccountRow> {
    sqlx::query_as::<_, AccountRow>(
        r"
        UPDATE accounts
        SET subscription = $2, auto_refill = $3, lago_customer_id = $4,
            stripe_customer_id = $5, is_zero_pro = $6, referred_by = $7,
            updated_at = NOW()
        WHERE user_id = $1
        RETURNING *
        ",
    )
    .bind(user_id.as_uuid())
    .bind(json_column(account.subscription.as_ref())?)
    .bind(json_column(account.auto_refill.as_ref())?)
    .bind(&account.lago_customer_id)
    .bind(&account.stripe_customer_id)
    .bind(account.is_zero_pro)
    .bind(&account.referred_by)
    .fetch_one(db)
    .await
    .map_err(StoreError::db("edit_account"))
}

pub(super) async fn get(pool: &PgPool, user_id: &UserId) -> Result<Option<Account>> {
    let row = sqlx::query_as::<_, AccountRow>("SELECT * FROM accounts WHERE user_id = $1")
        .bind(user_id.as_uuid())
        .fetch_optional(pool)
        .await
        .map_err(StoreError::db("get_account"))?;
    Ok(row.map(AccountRow::into_account))
}

pub(super) async fn find_by_stripe_customer(
    pool: &PgPool,
    customer_id: &str,
) -> Result<Option<Account>> {
    let row = sqlx::query_as::<_, AccountRow>(
        "SELECT * FROM accounts WHERE stripe_customer_id = $1 ORDER BY created_at LIMIT 1",
    )
    .bind(customer_id)
    .fetch_optional(pool)
    .await
    .map_err(StoreError::db("find_account_by_stripe_customer"))?;
    Ok(row.map(AccountRow::into_account))
}

/// Delete an account without ledger rows; the ledger is the audit trail
/// and keeps its foreign key.
pub(super) async fn delete(pool: &PgPool, user_id: &UserId) -> Result<()> {
    let deleted = sqlx::query(
        r"
        DELETE FROM accounts WHERE user_id = $1
          AND NOT EXISTS (SELECT 1 FROM credit_transactions WHERE user_id = $1)
        ",
    )
    .bind(user_id.as_uuid())
    .execute(pool)
    .await
    .map_err(StoreError::db("delete_account"))?;
    if deleted.rows_affected() == 1 {
        return Ok(());
    }
    if get(pool, user_id).await?.is_some() {
        return Err(StoreError::HasHistory {
            user_id: user_id.to_string(),
        });
    }
    Err(StoreError::NotFound {
        entity: "account",
        id: user_id.to_string(),
    })
}
