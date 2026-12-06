//! `RocksDB` storage implementation.
//!
//! This module provides the `RocksStore` implementation of the `Store` trait.

use std::path::Path;
use std::sync::Arc;

use rocksdb::{
    BoundColumnFamily, ColumnFamilyDescriptor, DBWithThreadMode, IteratorMode, MultiThreaded,
    Options, WriteBatch,
};

use z_billing_core::{Account, CreditTransaction, TransactionId, UsageEvent, UserId};

use crate::error::{Result, StoreError};
use crate::keys;
use crate::schema::{all_column_families, cf};
use crate::Store;

/// RocksDB-backed storage implementation.
pub struct RocksStore {
    db: Arc<DBWithThreadMode<MultiThreaded>>,
}

impl RocksStore {
    /// Open or create a `RocksDB` database at the given path.
    ///
    /// # Errors
    ///
    /// Returns an error if the database cannot be opened or created.
    pub fn open<P: AsRef<Path>>(path: P) -> Result<Self> {
        let mut opts = Options::default();
        opts.create_if_missing(true);
        opts.create_missing_column_families(true);

        let cf_descriptors: Vec<_> = all_column_families()
            .into_iter()
            .map(|name| ColumnFamilyDescriptor::new(name, Options::default()))
            .collect();

        let db = DBWithThreadMode::open_cf_descriptors(&opts, path, cf_descriptors)
            .map_err(|e| StoreError::Database(e.to_string()))?;

        Ok(Self { db: Arc::new(db) })
    }

    /// Get a column family handle.
    fn cf(&self, name: &str) -> Result<Arc<BoundColumnFamily<'_>>> {
        self.db
            .cf_handle(name)
            .ok_or_else(|| StoreError::Database(format!("column family not found: {name}")))
    }

    /// Serialize a value using CBOR.
    fn serialize<T: serde::Serialize>(value: &T) -> Result<Vec<u8>> {
        let mut buf = Vec::new();
        ciborium::into_writer(value, &mut buf)
            .map_err(|e| StoreError::Serialization(e.to_string()))?;
        Ok(buf)
    }

    /// Deserialize a value from CBOR.
    fn deserialize<T: serde::de::DeserializeOwned>(data: &[u8]) -> Result<T> {
        ciborium::from_reader(data).map_err(|e| StoreError::Serialization(e.to_string()))
    }
}

impl Store for RocksStore {
    // =========================================================================
    // Account Operations
    // =========================================================================

    fn put_account(&self, account: &Account) -> Result<()> {
        let cf = self.cf(cf::ACCOUNTS)?;
        let key = keys::account_key(&account.user_id);
        let value = Self::serialize(account)?;

        self.db
            .put_cf(&cf, key, value)
            .map_err(|e| StoreError::Database(e.to_string()))?;

        Ok(())
    }

    fn get_account(&self, user_id: &UserId) -> Result<Option<Account>> {
        let cf = self.cf(cf::ACCOUNTS)?;
        let key = keys::account_key(user_id);

        self.db
            .get_cf(&cf, key)
            .map_err(|e| StoreError::Database(e.to_string()))?
            .map(|data| Self::deserialize(&data))
            .transpose()
    }

    fn find_account_by_stripe_customer(&self, _customer_id: &str) -> Result<Option<Account>> {
        // RocksDB backend does not index by stripe_customer_id.
        // This is only used as a webhook fallback and production uses PgStore.
        Ok(None)
    }

    fn delete_account(&self, user_id: &UserId) -> Result<()> {
        let cf = self.cf(cf::ACCOUNTS)?;
        let key = keys::account_key(user_id);

        // Check if account exists
        if self.get_account(user_id)?.is_none() {
            return Err(StoreError::NotFound {
                entity: "Account",
                id: user_id.to_string(),
            });
        }

        self.db
            .delete_cf(&cf, key)
            .map_err(|e| StoreError::Database(e.to_string()))?;

        Ok(())
    }

    /// Update account balance by delta.
    ///
    /// # Warning
    ///
    /// This operation is NOT atomic under concurrent access. For production use,
    /// prefer the compound operations [`process_usage`] and [`add_credits`] which
    /// use `WriteBatch` to ensure atomicity within a single operation.
    ///
    /// For true atomic read-modify-write semantics under concurrent access,
    /// the store should be migrated to use `OptimisticTransactionDB` or implement
    /// application-level optimistic locking.
    ///
    /// # Deprecation Notice
    ///
    /// This method is deprecated in favor of `add_credits` and `process_usage`,
    /// which provide atomic operations with proper transaction recording. Direct
    /// balance updates bypass the transaction audit trail and are not safe under
    /// concurrent access. This method may be removed in a future version.
    #[allow(deprecated)] // Implementing deprecated trait method
    fn update_balance(&self, user_id: &UserId, delta_cents: i64) -> Result<i64> {
        let cf = self.cf(cf::ACCOUNTS)?;
        let key = keys::account_key(user_id);

        // Get current account
        let mut account = self.get_account(user_id)?.ok_or(StoreError::NotFound {
            entity: "Account",
            id: user_id.to_string(),
        })?;

        // Update balance
        account.balance_cents += delta_cents;
        account.updated_at = chrono::Utc::now();

        // Track lifetime stats
        if delta_cents > 0 {
            // This is a simplified approach; the actual type tracking happens in the service
        } else {
            account.lifetime_used_cents += delta_cents.abs();
        }

        let value = Self::serialize(&account)?;
        self.db
            .put_cf(&cf, key, value)
            .map_err(|e| StoreError::Database(e.to_string()))?;

        Ok(account.balance_cents)
    }

    // =========================================================================
    // Transaction Operations
    // =========================================================================

    fn put_transaction(&self, transaction: &CreditTransaction) -> Result<()> {
        let cf_tx = self.cf(cf::TRANSACTIONS)?;
        let cf_by_user = self.cf(cf::TRANSACTIONS_BY_USER)?;

        let tx_key = keys::transaction_key(&transaction.id);
        let user_tx_key = keys::user_transaction_key(&transaction.user_id, &transaction.id);
        let value = Self::serialize(transaction)?;

        let mut batch = WriteBatch::default();
        batch.put_cf(&cf_tx, &tx_key, &value);
        batch.put_cf(&cf_by_user, &user_tx_key, []); // Index entry (empty value)

        self.db
            .write(batch)
            .map_err(|e| StoreError::Database(e.to_string()))?;

        Ok(())
    }

    fn get_transaction(&self, transaction_id: &TransactionId) -> Result<Option<CreditTransaction>> {
        let cf = self.cf(cf::TRANSACTIONS)?;
        let key = keys::transaction_key(transaction_id);

        self.db
            .get_cf(&cf, key)
            .map_err(|e| StoreError::Database(e.to_string()))?
            .map(|data| Self::deserialize(&data))
            .transpose()
    }

    fn list_transactions_by_user(
        &self,
        user_id: &UserId,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<CreditTransaction>> {
        let cf_by_user = self.cf(cf::TRANSACTIONS_BY_USER)?;
        let prefix = keys::user_transactions_prefix(user_id);

        let mut transactions = Vec::new();
        let mut skipped = 0;

        // Create an upper bound key by appending 0xFF bytes to the prefix
        // This ensures we start just past the last possible transaction for this user
        let mut upper_bound = prefix.clone();
        upper_bound.extend([0xFF; 16]); // Max ULID bytes

        // Iterate in reverse order (newest first) starting from the upper bound
        let iter = self.db.iterator_cf(
            &cf_by_user,
            IteratorMode::From(&upper_bound, rocksdb::Direction::Reverse),
        );

        // Iterate directly in reverse - no need to collect and reverse
        for item in iter {
            let (key, _) = item.map_err(|e| StoreError::Database(e.to_string()))?;

            // Stop if we've moved past this user's keys
            if !key.starts_with(&prefix) {
                break;
            }

            // Handle pagination offset
            if skipped < offset {
                skipped += 1;
                continue;
            }

            // Stop once we have enough
            if transactions.len() >= limit {
                break;
            }

            let tx_id = keys::extract_transaction_id_from_user_key(&key)?;
            if let Some(tx) = self.get_transaction(&tx_id)? {
                transactions.push(tx);
            }
        }

        Ok(transactions)
    }

    fn sum_monthly_allowance_since(
        &self,
        user_id: &UserId,
        since: chrono::DateTime<chrono::Utc>,
    ) -> Result<i64> {
        let cf_by_user = self.cf(cf::TRANSACTIONS_BY_USER)?;
        let prefix = keys::user_transactions_prefix(user_id);

        let mut upper_bound = prefix.clone();
        upper_bound.extend([0xFF; 16]);

        let iter = self.db.iterator_cf(
            &cf_by_user,
            IteratorMode::From(&upper_bound, rocksdb::Direction::Reverse),
        );

        let mut total: i64 = 0;
        for item in iter {
            let (key, _) = item.map_err(|e| StoreError::Database(e.to_string()))?;
            if !key.starts_with(&prefix) {
                break;
            }

            let tx_id = keys::extract_transaction_id_from_user_key(&key)?;
            if let Some(tx) = self.get_transaction(&tx_id)? {
                if tx.created_at < since {
                    break;
                }
                if tx.transaction_type == z_billing_core::TransactionType::MonthlyAllowance {
                    total += tx.amount_cents;
                }
            }
        }

        Ok(total)
    }

    fn has_referral_bonus(&self, user_id: &UserId) -> Result<bool> {
        let cf_by_user = self.cf(cf::TRANSACTIONS_BY_USER)?;
        let prefix = keys::user_transactions_prefix(user_id);

        let mut upper_bound = prefix.clone();
        upper_bound.extend([0xFF; 16]);

        let iter = self.db.iterator_cf(
            &cf_by_user,
            IteratorMode::From(&upper_bound, rocksdb::Direction::Reverse),
        );

        for item in iter {
            let (key, _) = item.map_err(|e| StoreError::Database(e.to_string()))?;
            if !key.starts_with(&prefix) {
                break;
            }

            let tx_id = keys::extract_transaction_id_from_user_key(&key)?;
            if let Some(tx) = self.get_transaction(&tx_id)? {
                if tx.transaction_type == z_billing_core::TransactionType::ReferralBonus {
                    return Ok(true);
                }
            }
        }

        Ok(false)
    }

    // =========================================================================
    // Usage Event Operations
    // =========================================================================

    fn has_usage_event(&self, event_id: &str) -> Result<bool> {
        let cf = self.cf(cf::USAGE_EVENTS)?;
        let key = keys::usage_event_key(event_id);

        let exists = self
            .db
            .get_cf(&cf, key)
            .map_err(|e| StoreError::Database(e.to_string()))?
            .is_some();

        Ok(exists)
    }

    fn put_usage_event(&self, event: &UsageEvent) -> Result<()> {
        let cf = self.cf(cf::USAGE_EVENTS)?;
        let key = keys::usage_event_key(&event.event_id);
        let value = Self::serialize(event)?;

        self.db
            .put_cf(&cf, key, value)
            .map_err(|e| StoreError::Database(e.to_string()))?;

        Ok(())
    }

    fn get_usage_event(&self, event_id: &str) -> Result<Option<UsageEvent>> {
        let cf = self.cf(cf::USAGE_EVENTS)?;
        let key = keys::usage_event_key(event_id);

        self.db
            .get_cf(&cf, key)
            .map_err(|e| StoreError::Database(e.to_string()))?
            .map(|data| Self::deserialize(&data))
            .transpose()
    }

    // =========================================================================
    // Webhook Idempotency
    // =========================================================================

    fn has_webhook_event(&self, event_id: &str) -> Result<bool> {
        let key = format!("webhook:{event_id}");
        self.has_usage_event(&key)
    }

    fn record_webhook_event(&self, event_id: &str, source: &str) -> Result<()> {
        let key = format!("webhook:{event_id}");
        let cf = self.cf(cf::USAGE_EVENTS)?;
        let value = serde_json::json!({
            "source": source,
            "recorded_at": chrono::Utc::now().to_rfc3339()
        });
        self.db
            .put_cf(&cf, key.as_bytes(), value.to_string().as_bytes())
            .map_err(|e| StoreError::Database(e.to_string()))
    }

    // =========================================================================
    // Compound Operations
    // =========================================================================

    fn process_usage(&self, event: &UsageEvent, transaction: &CreditTransaction) -> Result<i64> {
        // Check for duplicate event
        if self.has_usage_event(&event.event_id)? {
            return Err(StoreError::DuplicateEvent {
                event_id: event.event_id.clone(),
            });
        }

        // Get current account
        let mut account = self
            .get_account(&event.user_id)?
            .ok_or(StoreError::NotFound {
                entity: "Account",
                id: event.user_id.to_string(),
            })?;

        // Check sufficient balance
        if account.balance_cents < event.cost_cents {
            return Err(StoreError::InsufficientCredits {
                balance: account.balance_cents,
                required: event.cost_cents,
            });
        }

        // Prepare updates
        let cf_accounts = self.cf(cf::ACCOUNTS)?;
        let cf_tx = self.cf(cf::TRANSACTIONS)?;
        let cf_tx_by_user = self.cf(cf::TRANSACTIONS_BY_USER)?;
        let cf_usage = self.cf(cf::USAGE_EVENTS)?;

        // Update account
        account.balance_cents -= event.cost_cents;
        account.lifetime_used_cents += event.cost_cents;
        account.updated_at = chrono::Utc::now();

        let account_key = keys::account_key(&event.user_id);
        let tx_key = keys::transaction_key(&transaction.id);
        let user_tx_key = keys::user_transaction_key(&event.user_id, &transaction.id);
        let event_key = keys::usage_event_key(&event.event_id);

        let account_value = Self::serialize(&account)?;
        let tx_value = Self::serialize(transaction)?;
        let event_value = Self::serialize(event)?;

        // Write atomically
        let mut batch = WriteBatch::default();
        batch.put_cf(&cf_accounts, &account_key, &account_value);
        batch.put_cf(&cf_tx, &tx_key, &tx_value);
        batch.put_cf(&cf_tx_by_user, &user_tx_key, []);
        batch.put_cf(&cf_usage, &event_key, &event_value);

        self.db
            .write(batch)
            .map_err(|e| StoreError::Database(e.to_string()))?;

        Ok(account.balance_cents)
    }

    fn add_credits(
        &self,
        user_id: &UserId,
        amount_cents: i64,
        transaction: &CreditTransaction,
    ) -> Result<i64> {
        // Get current account
        let mut account = self.get_account(user_id)?.ok_or(StoreError::NotFound {
            entity: "Account",
            id: user_id.to_string(),
        })?;

        // Prepare updates
        let cf_accounts = self.cf(cf::ACCOUNTS)?;
        let cf_tx = self.cf(cf::TRANSACTIONS)?;
        let cf_tx_by_user = self.cf(cf::TRANSACTIONS_BY_USER)?;

        // Update account
        account.balance_cents += amount_cents;
        account.updated_at = chrono::Utc::now();

        // Track lifetime stats based on transaction type
        match transaction.transaction_type {
            z_billing_core::TransactionType::Purchase
            | z_billing_core::TransactionType::AutoRefill => {
                account.lifetime_purchased_cents += amount_cents;
            }
            z_billing_core::TransactionType::SubscriptionGrant
            | z_billing_core::TransactionType::Bonus => {
                account.lifetime_granted_cents += amount_cents;
            }
            _ => {}
        }

        let account_key = keys::account_key(user_id);
        let tx_key = keys::transaction_key(&transaction.id);
        let user_tx_key = keys::user_transaction_key(user_id, &transaction.id);

        let account_value = Self::serialize(&account)?;
        let tx_value = Self::serialize(transaction)?;

        // Write atomically
        let mut batch = WriteBatch::default();
        batch.put_cf(&cf_accounts, &account_key, &account_value);
        batch.put_cf(&cf_tx, &tx_key, &tx_value);
        batch.put_cf(&cf_tx_by_user, &user_tx_key, []);

        self.db
            .write(batch)
            .map_err(|e| StoreError::Database(e.to_string()))?;

        Ok(account.balance_cents)
    }
}

#[cfg(test)]
mod tests;
