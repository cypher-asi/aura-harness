//! Storage layer for z-billing.
//!
//! [`Store`] is the persistence boundary: accounts, the credit ledger,
//! usage events (for idempotency) and processed webhooks. [`PgStore`] is
//! the production backend; [`MemoryStore`] keeps everything in memory for
//! tests and local runs.
//!
//! # Invariants
//!
//! - A balance changes only through [`Store::credit`] and
//!   [`Store::process_usage`], each of which locks the account, writes the
//!   ledger row with the balance it produced, and commits both or neither.
//! - [`Store::put_account`] never changes money: on an existing account it
//!   writes only the profile fields (subscription, auto-refill, Lago and
//!   Stripe ids, `is_zero_pro`, `referred_by`, `updated_at`). Balances,
//!   lifetime counters and grant stamps are left alone.
//! - [`Store::edit_account`] changes profile fields under the account's
//!   lock, on the row as it is now: two concurrent edits (a webhook and a
//!   settings change) each keep the other's fields. Handlers edit through
//!   it; `put_account` is for inserts and test setup.
//! - A grant's guard ([`CreditGuard`]) is checked under the account's lock,
//!   so a guarded grant happens at most once however many requests race.
//! - A usage event is debited at most once: a second event with the same
//!   id fails with [`StoreError::DuplicateEvent`].
//! - A webhook is claimed before it's handled; a claim never completed
//!   can be taken again after [`WEBHOOK_CLAIM_TTL`].
//! - An auto-refill is claimed under the account's lock before the card
//!   is charged, so one caller at a time holds it, and a paid refill is
//!   credited once ([`refill`]).

#![forbid(unsafe_code)]
#![warn(missing_docs)]

pub mod error;
pub mod guard;
pub mod memory;
pub mod postgres;
pub mod refill;
#[doc(hidden)]
pub mod testing;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use z_billing_core::{Account, CreditTransaction, TransactionId, UsageEvent, UserId};

pub use error::{Result, StoreError};
pub use guard::{CreditGuard, CreditRequest, GrantStamps, GrantState};
pub use memory::MemoryStore;
pub use postgres::PgStore;
pub use refill::{RefillClaim, RefillOutcome, RefillState, AUTO_REFILL_CLAIM_TTL};

/// How long a webhook claim that was never completed blocks a retry: after
/// it, the handler is taken to have crashed and the event can be claimed
/// again.
pub const WEBHOOK_CLAIM_TTL: chrono::TimeDelta = chrono::TimeDelta::minutes(10);

/// The storage operations z-billing needs.
#[async_trait]
pub trait Store: Send + Sync {
    /// Insert the account if no account exists for its user. Returns
    /// whether it was inserted.
    async fn create_account(&self, account: &Account) -> Result<bool>;

    /// Insert the account, or update an existing one's profile fields
    /// (never its balance, lifetime counters or grant stamps).
    ///
    /// It writes back every profile field of `account`, so a read, change
    /// and put can undo a concurrent writer's field: handlers change an
    /// existing account with [`Store::edit_account`] instead.
    async fn put_account(&self, account: &Account) -> Result<()>;

    /// Apply `edit` to the account as it is now, under its lock, and save
    /// its profile fields (subscription, auto-refill, Lago and Stripe ids,
    /// `is_zero_pro`, `referred_by`) with a new `updated_at`. Changes
    /// `edit` makes to anything else (the balance, counters, grant stamps)
    /// are not saved. Returns the account as stored.
    ///
    /// Fails with [`StoreError::NotFound`] without an account.
    async fn edit_account(
        &self,
        user_id: &UserId,
        edit: &(dyn for<'a> Fn(&'a mut Account) + Send + Sync),
    ) -> Result<Account>;

    /// Get an account by user ID.
    async fn get_account(&self, user_id: &UserId) -> Result<Option<Account>>;

    /// Find an account by its Stripe customer ID.
    async fn find_account_by_stripe_customer(&self, customer_id: &str) -> Result<Option<Account>>;

    /// Delete an account. Fails with [`StoreError::NotFound`] when it
    /// doesn't exist and [`StoreError::HasHistory`] when it has ledger rows.
    async fn delete_account(&self, user_id: &UserId) -> Result<()>;

    /// Get a ledger row by ID.
    async fn get_transaction(&self, id: &TransactionId) -> Result<Option<CreditTransaction>>;

    /// List a user's ledger rows, newest first.
    async fn list_transactions_by_user(
        &self,
        user_id: &UserId,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<CreditTransaction>>;

    /// Sum the `monthly_allowance` credits a user got at or after `since`.
    async fn sum_monthly_allowance_since(
        &self,
        user_id: &UserId,
        since: DateTime<Utc>,
    ) -> Result<i64>;

    /// Whether the user ever received a `referral_bonus` credit.
    async fn has_referral_bonus(&self, user_id: &UserId) -> Result<bool>;

    /// Get a processed usage event by ID.
    async fn get_usage_event(&self, event_id: &str) -> Result<Option<UsageEvent>>;

    /// Record a usage event and debit its cost, atomically. Returns the
    /// new balance.
    ///
    /// Fails with [`StoreError::DuplicateEvent`] when the event ID was
    /// seen before, [`StoreError::InsufficientCredits`] when the balance is
    /// below the cost (nothing is written), [`StoreError::NotFound`] without
    /// an account and [`StoreError::InvalidAmount`] for a negative cost.
    async fn process_usage(
        &self,
        event: &UsageEvent,
        transaction: &CreditTransaction,
    ) -> Result<i64>;

    /// Credit an account if the request's guard allows it, atomically with
    /// its ledger row and grant stamp. Returns the new balance, or `None`
    /// when the guard said no (nothing is written).
    ///
    /// Fails with [`StoreError::NotFound`] without an account and
    /// [`StoreError::InvalidAmount`] unless the amount is positive.
    async fn credit(&self, request: &CreditRequest) -> Result<Option<i64>>;

    /// Claim a webhook event before handling it, at time `now`. Returns
    /// `false` when it was completed already or another handler holds a
    /// claim younger than [`WEBHOOK_CLAIM_TTL`].
    async fn claim_webhook_event(
        &self,
        event_id: &str,
        source: &str,
        now: DateTime<Utc>,
    ) -> Result<bool>;

    /// Mark a claimed webhook event as handled.
    async fn complete_webhook_event(&self, event_id: &str) -> Result<()>;

    /// Drop a claim that was never completed, so the sender's retry is
    /// handled.
    async fn release_webhook_event(&self, event_id: &str) -> Result<()>;

    /// Claim the account's auto-refill at `now`, when one is due
    /// ([`RefillClaim::due`]). Returns `None` when it isn't due or another
    /// caller holds a live claim; at most one of several racing callers
    /// gets a claim.
    ///
    /// Fails with [`StoreError::NotFound`] without an account.
    async fn claim_auto_refill(
        &self,
        user_id: &UserId,
        now: DateTime<Utc>,
    ) -> Result<Option<RefillClaim>>;

    /// Finish a claimed refill with its outcome, atomically: a paid one is
    /// credited with its ledger row. The claim is cleared, and the account
    /// moves to its next refill number unless the outcome is
    /// [`RefillOutcome::Unknown`]. Returns the new balance of a credited
    /// refill; `None` when nothing was credited, including a claim whose
    /// refill was finished already (nothing is written then).
    ///
    /// Fails with [`StoreError::NotFound`] without an account and
    /// [`StoreError::InvalidAmount`] when a paid row doesn't match the
    /// claim's user and amount.
    async fn finish_auto_refill(
        &self,
        claim: &RefillClaim,
        outcome: &RefillOutcome,
    ) -> Result<Option<i64>>;

    /// Get the account, creating it with a zero balance when it doesn't
    /// exist. Safe under concurrent calls: all of them get the same account.
    async fn get_or_create_account(&self, user_id: &UserId) -> Result<Account> {
        if let Some(account) = self.get_account(user_id).await? {
            return Ok(account);
        }
        if self.create_account(&Account::new(*user_id)).await? {
            tracing::info!(user_id = %user_id, "Auto-created billing account");
        }
        self.get_account(user_id)
            .await?
            .ok_or_else(|| StoreError::NotFound {
                entity: "account",
                id: user_id.to_string(),
            })
    }

    /// Credit `transaction` unconditionally. Returns the new balance.
    async fn add_credits(&self, transaction: &CreditTransaction) -> Result<i64> {
        let request = CreditRequest::always(transaction.clone());
        // `CreditGuard::Always` never refuses; a `None` here would be a
        // store bug, reported rather than unwrapped.
        self.credit(&request)
            .await?
            .ok_or_else(|| StoreError::Serialization("unguarded credit was refused".into()))
    }
}
