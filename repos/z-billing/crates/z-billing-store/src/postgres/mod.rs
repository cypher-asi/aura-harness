//! PostgreSQL storage backend for z-billing.
//!
//! Every operation is a native async sqlx query; nothing blocks the
//! runtime. Pools made by [`PgStore::connect`] wait at most
//! [`ACQUIRE_TIMEOUT`] for a connection, and each statement is cut off by
//! the server after [`STATEMENT_TIMEOUT`] (lock waits included).
//!
//! The balance-moving writes (`credit`, `process_usage`) each run in one
//! database transaction that locks the account row with `FOR UPDATE`
//! before it reads anything it decides on (see `ledger.rs`).

use std::time::Duration;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::PgPool;
use z_billing_core::{Account, CreditTransaction, TransactionId, UsageEvent, UserId};

use crate::error::{Result, StoreError};
use crate::guard::CreditRequest;
use crate::refill::{RefillClaim, RefillOutcome};
use crate::Store;

mod accounts;
mod ledger;
mod queries;
mod refills;
mod rows;
mod webhooks;

/// Longest a query waits for a pooled connection.
pub const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(10);

/// The server-side `statement_timeout` set on every pooled connection.
pub const STATEMENT_TIMEOUT: &str = "30s";

/// Connections in a pool made by [`PgStore::connect`].
const MAX_CONNECTIONS: u32 = 20;

/// PostgreSQL-backed store for z-billing.
#[derive(Debug, Clone)]
pub struct PgStore {
    pool: PgPool,
}

impl PgStore {
    /// Wrap an existing pool. The pool's own timeouts apply.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Connect to the database at `url` with the store's timeouts.
    ///
    /// # Errors
    ///
    /// When the URL doesn't parse or the database can't be reached.
    pub async fn connect(url: &str) -> Result<Self> {
        let options: PgConnectOptions = url.parse().map_err(StoreError::db("connect"))?;
        Self::connect_with(options).await
    }

    /// Connect with `options` (a test's `search_path`, say) plus the
    /// store's timeouts.
    ///
    /// # Errors
    ///
    /// When the database can't be reached.
    pub async fn connect_with(options: PgConnectOptions) -> Result<Self> {
        let options = options.options([("statement_timeout", STATEMENT_TIMEOUT)]);
        let pool = PgPoolOptions::new()
            .max_connections(MAX_CONNECTIONS)
            .acquire_timeout(ACQUIRE_TIMEOUT)
            .connect_with(options)
            .await
            .map_err(StoreError::db("connect"))?;
        Ok(Self { pool })
    }

    /// Run the schema migrations (`migrations/`) that haven't run yet.
    ///
    /// # Errors
    ///
    /// When a migration fails or the applied ones don't match the files.
    pub async fn migrate(&self) -> Result<()> {
        sqlx::migrate!("./migrations").run(&self.pool).await?;
        Ok(())
    }

    /// The connection pool.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }
}

#[async_trait]
impl Store for PgStore {
    async fn create_account(&self, account: &Account) -> Result<bool> {
        accounts::create(&self.pool, account).await
    }

    async fn put_account(&self, account: &Account) -> Result<()> {
        accounts::put(&self.pool, account).await
    }

    async fn edit_account(
        &self,
        user_id: &UserId,
        edit: &(dyn for<'a> Fn(&'a mut Account) + Send + Sync),
    ) -> Result<Account> {
        accounts::edit(&self.pool, user_id, edit).await
    }

    async fn get_account(&self, user_id: &UserId) -> Result<Option<Account>> {
        accounts::get(&self.pool, user_id).await
    }

    async fn find_account_by_stripe_customer(&self, customer_id: &str) -> Result<Option<Account>> {
        accounts::find_by_stripe_customer(&self.pool, customer_id).await
    }

    async fn delete_account(&self, user_id: &UserId) -> Result<()> {
        accounts::delete(&self.pool, user_id).await
    }

    async fn get_transaction(&self, id: &TransactionId) -> Result<Option<CreditTransaction>> {
        queries::get_transaction(&self.pool, id).await
    }

    async fn list_transactions_by_user(
        &self,
        user_id: &UserId,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<CreditTransaction>> {
        queries::list_transactions(&self.pool, user_id, limit, offset).await
    }

    async fn sum_monthly_allowance_since(
        &self,
        user_id: &UserId,
        since: DateTime<Utc>,
    ) -> Result<i64> {
        queries::sum_monthly_allowance_since(&self.pool, user_id, since).await
    }

    async fn has_referral_bonus(&self, user_id: &UserId) -> Result<bool> {
        queries::has_referral_bonus(&self.pool, user_id).await
    }

    async fn get_usage_event(&self, event_id: &str) -> Result<Option<UsageEvent>> {
        queries::get_usage_event(&self.pool, event_id).await
    }

    async fn process_usage(
        &self,
        event: &UsageEvent,
        transaction: &CreditTransaction,
    ) -> Result<i64> {
        ledger::process_usage(&self.pool, event, transaction).await
    }

    async fn credit(&self, request: &CreditRequest) -> Result<Option<i64>> {
        ledger::credit(&self.pool, request).await
    }

    async fn claim_webhook_event(
        &self,
        event_id: &str,
        source: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        webhooks::claim(&self.pool, event_id, source, now).await
    }

    async fn claim_auto_refill(
        &self,
        user_id: &UserId,
        now: DateTime<Utc>,
    ) -> Result<Option<RefillClaim>> {
        refills::claim(&self.pool, user_id, now).await
    }

    async fn finish_auto_refill(
        &self,
        claim: &RefillClaim,
        outcome: &RefillOutcome,
    ) -> Result<Option<i64>> {
        refills::finish(&self.pool, claim, outcome).await
    }

    async fn complete_webhook_event(&self, event_id: &str) -> Result<()> {
        webhooks::complete(&self.pool, event_id).await
    }

    async fn release_webhook_event(&self, event_id: &str) -> Result<()> {
        webhooks::release(&self.pool, event_id).await
    }
}
