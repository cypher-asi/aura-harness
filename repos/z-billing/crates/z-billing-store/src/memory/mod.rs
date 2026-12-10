//! An in-memory [`Store`]: one lock over every table, so each operation is
//! atomic. For tests and local runs; nothing survives the process.

use std::collections::HashMap;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use tokio::sync::Mutex;
use z_billing_core::{
    Account, CreditTransaction, TransactionId, TransactionType, UsageEvent, UserId,
};

use crate::error::{Result, StoreError};
use crate::guard::{CreditRequest, GrantState};
use crate::refill::{RefillClaim, RefillOutcome, RefillState};
use crate::{Store, WEBHOOK_CLAIM_TTL};

mod refill;

/// A processed webhook: when it was claimed and whether it completed.
#[derive(Debug, Clone, Copy)]
struct WebhookClaim {
    claimed_at: DateTime<Utc>,
    completed: bool,
}

#[derive(Debug, Default)]
struct Tables {
    accounts: HashMap<UserId, Account>,
    transactions: Vec<CreditTransaction>,
    usage_events: HashMap<String, UsageEvent>,
    webhooks: HashMap<String, WebhookClaim>,
    refills: HashMap<UserId, RefillState>,
}

impl Tables {
    fn account_mut(&mut self, user_id: &UserId) -> Result<&mut Account> {
        self.accounts
            .get_mut(user_id)
            .ok_or_else(|| not_found(user_id))
    }

    fn referral_bonuses(&self, user_id: &UserId) -> i64 {
        let count = self
            .transactions
            .iter()
            .filter(|tx| {
                tx.user_id == *user_id && tx.transaction_type == TransactionType::ReferralBonus
            })
            .count();
        i64::try_from(count).unwrap_or(i64::MAX)
    }
}

fn not_found(user_id: &UserId) -> StoreError {
    StoreError::NotFound {
        entity: "account",
        id: user_id.to_string(),
    }
}

/// Copy the profile fields `put_account` may change onto `stored`.
fn update_profile(stored: &mut Account, from: &Account) {
    stored.subscription.clone_from(&from.subscription);
    stored.auto_refill.clone_from(&from.auto_refill);
    stored.lago_customer_id.clone_from(&from.lago_customer_id);
    stored
        .stripe_customer_id
        .clone_from(&from.stripe_customer_id);
    stored.is_zero_pro = from.is_zero_pro;
    stored.referred_by.clone_from(&from.referred_by);
    stored.updated_at = from.updated_at;
}

/// An in-memory store.
#[derive(Debug, Default)]
pub struct MemoryStore {
    tables: Mutex<Tables>,
}

impl MemoryStore {
    /// An empty store.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl Store for MemoryStore {
    async fn create_account(&self, account: &Account) -> Result<bool> {
        let mut tables = self.tables.lock().await;
        if tables.accounts.contains_key(&account.user_id) {
            return Ok(false);
        }
        tables.accounts.insert(account.user_id, account.clone());
        Ok(true)
    }

    async fn put_account(&self, account: &Account) -> Result<()> {
        let mut tables = self.tables.lock().await;
        match tables.accounts.get_mut(&account.user_id) {
            Some(stored) => update_profile(stored, account),
            None => {
                tables.accounts.insert(account.user_id, account.clone());
            }
        }
        Ok(())
    }

    async fn edit_account(
        &self,
        user_id: &UserId,
        edit: &(dyn for<'a> Fn(&'a mut Account) + Send + Sync),
    ) -> Result<Account> {
        let mut tables = self.tables.lock().await;
        let stored = tables.account_mut(user_id)?;
        let mut edited = stored.clone();
        edit(&mut edited);
        edited.updated_at = Utc::now();
        update_profile(stored, &edited);
        Ok(stored.clone())
    }

    async fn get_account(&self, user_id: &UserId) -> Result<Option<Account>> {
        Ok(self.tables.lock().await.accounts.get(user_id).cloned())
    }

    async fn find_account_by_stripe_customer(&self, customer_id: &str) -> Result<Option<Account>> {
        let tables = self.tables.lock().await;
        Ok(tables
            .accounts
            .values()
            .find(|a| a.stripe_customer_id.as_deref() == Some(customer_id))
            .cloned())
    }

    async fn delete_account(&self, user_id: &UserId) -> Result<()> {
        let mut tables = self.tables.lock().await;
        if !tables.accounts.contains_key(user_id) {
            return Err(not_found(user_id));
        }
        if tables.transactions.iter().any(|tx| tx.user_id == *user_id) {
            return Err(StoreError::HasHistory {
                user_id: user_id.to_string(),
            });
        }
        tables.accounts.remove(user_id);
        Ok(())
    }

    async fn get_transaction(&self, id: &TransactionId) -> Result<Option<CreditTransaction>> {
        let tables = self.tables.lock().await;
        Ok(tables.transactions.iter().find(|tx| tx.id == *id).cloned())
    }

    async fn list_transactions_by_user(
        &self,
        user_id: &UserId,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<CreditTransaction>> {
        let tables = self.tables.lock().await;
        let mut rows: Vec<_> = tables
            .transactions
            .iter()
            .filter(|tx| tx.user_id == *user_id)
            .cloned()
            .collect();
        rows.sort_by(|a, b| {
            (b.created_at, b.id.to_string()).cmp(&(a.created_at, a.id.to_string()))
        });
        Ok(rows.into_iter().skip(offset).take(limit).collect())
    }

    async fn sum_monthly_allowance_since(
        &self,
        user_id: &UserId,
        since: DateTime<Utc>,
    ) -> Result<i64> {
        let tables = self.tables.lock().await;
        Ok(tables
            .transactions
            .iter()
            .filter(|tx| {
                tx.user_id == *user_id
                    && tx.transaction_type == TransactionType::MonthlyAllowance
                    && tx.created_at >= since
            })
            .map(|tx| tx.amount_cents)
            .sum())
    }

    async fn has_referral_bonus(&self, user_id: &UserId) -> Result<bool> {
        Ok(self.tables.lock().await.referral_bonuses(user_id) > 0)
    }

    async fn get_usage_event(&self, event_id: &str) -> Result<Option<UsageEvent>> {
        Ok(self.tables.lock().await.usage_events.get(event_id).cloned())
    }

    async fn process_usage(
        &self,
        event: &UsageEvent,
        transaction: &CreditTransaction,
    ) -> Result<i64> {
        if event.cost_cents < 0 {
            return Err(StoreError::InvalidAmount {
                operation: "process_usage",
                amount_cents: event.cost_cents,
            });
        }
        let mut tables = self.tables.lock().await;
        if tables.usage_events.contains_key(&event.event_id) {
            return Err(StoreError::DuplicateEvent {
                event_id: event.event_id.clone(),
            });
        }
        let account = tables.account_mut(&event.user_id)?;
        if account.balance_cents < event.cost_cents {
            return Err(StoreError::InsufficientCredits {
                balance: account.balance_cents,
                required: event.cost_cents,
            });
        }
        account.balance_cents -= event.cost_cents;
        account.lifetime_used_cents += event.cost_cents;
        account.updated_at = Utc::now();
        let balance = account.balance_cents;
        let mut row = transaction.clone();
        row.balance_after_cents = balance;
        tables.transactions.push(row);
        tables
            .usage_events
            .insert(event.event_id.clone(), event.clone());
        Ok(balance)
    }

    async fn credit(&self, request: &CreditRequest) -> Result<Option<i64>> {
        let tx = &request.transaction;
        if tx.amount_cents <= 0 {
            return Err(StoreError::InvalidAmount {
                operation: "credit",
                amount_cents: tx.amount_cents,
            });
        }
        let mut tables = self.tables.lock().await;
        let referral_bonuses = tables.referral_bonuses(&tx.user_id);
        let account = tables.account_mut(&tx.user_id)?;
        let state = GrantState {
            signup_grant_at: account.signup_grant_at,
            last_daily_grant_at: account.last_daily_grant_at,
            last_monthly_grant_at: account.last_monthly_grant_at,
            referral_bonuses,
        };
        if !request.guard.allows(&state) {
            return Ok(None);
        }
        apply_credit(account, request);
        let balance = account.balance_cents;
        let mut row = tx.clone();
        row.balance_after_cents = balance;
        tables.transactions.push(row);
        Ok(Some(balance))
    }

    async fn claim_webhook_event(
        &self,
        event_id: &str,
        _source: &str,
        now: DateTime<Utc>,
    ) -> Result<bool> {
        let mut tables = self.tables.lock().await;
        let claimable = tables
            .webhooks
            .get(event_id)
            .is_none_or(|c| !c.completed && c.claimed_at < now - WEBHOOK_CLAIM_TTL);
        if claimable {
            let claim = WebhookClaim {
                claimed_at: now,
                completed: false,
            };
            tables.webhooks.insert(event_id.to_string(), claim);
        }
        Ok(claimable)
    }

    async fn complete_webhook_event(&self, event_id: &str) -> Result<()> {
        if let Some(claim) = self.tables.lock().await.webhooks.get_mut(event_id) {
            claim.completed = true;
        }
        Ok(())
    }

    async fn claim_auto_refill(
        &self,
        user_id: &UserId,
        now: DateTime<Utc>,
    ) -> Result<Option<RefillClaim>> {
        refill::claim(&mut *self.tables.lock().await, user_id, now)
    }

    async fn finish_auto_refill(
        &self,
        claim: &RefillClaim,
        outcome: &RefillOutcome,
    ) -> Result<Option<i64>> {
        refill::finish(&mut *self.tables.lock().await, claim, outcome)
    }

    async fn release_webhook_event(&self, event_id: &str) -> Result<()> {
        let mut tables = self.tables.lock().await;
        if tables.webhooks.get(event_id).is_some_and(|c| !c.completed) {
            tables.webhooks.remove(event_id);
        }
        Ok(())
    }
}

/// Add a credit that passed its guard to the account, with its counters
/// and stamps.
fn apply_credit(account: &mut Account, request: &CreditRequest) {
    let now = Utc::now();
    let (purchased, granted) = request.lifetime_split();
    let stamps = request.guard.stamps(now);
    account.balance_cents += request.transaction.amount_cents;
    account.lifetime_purchased_cents += purchased;
    account.lifetime_granted_cents += granted;
    if stamps.signup_grant_at.is_some() {
        account.signup_grant_at = stamps.signup_grant_at;
    }
    if stamps.last_daily_grant_at.is_some() {
        account.last_daily_grant_at = stamps.last_daily_grant_at;
    }
    if stamps.last_monthly_grant_at.is_some() {
        account.last_monthly_grant_at = stamps.last_monthly_grant_at;
    }
    account.updated_at = now;
}
