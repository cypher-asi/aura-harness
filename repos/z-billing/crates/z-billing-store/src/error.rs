//! Error types for z-billing storage.

/// Result type for storage operations.
pub type Result<T> = std::result::Result<T, StoreError>;

/// Errors that can occur in storage operations.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// A database query failed; `op` names the store operation.
    #[error("database error in {op}: {source}")]
    Database {
        /// The store operation that failed, such as `credit`.
        op: &'static str,
        /// The driver's error.
        #[source]
        source: sqlx::Error,
    },

    /// Running the schema migrations failed.
    #[error("migration failed: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),

    /// A stored value could not be encoded or decoded.
    #[error("serialization error: {0}")]
    Serialization(String),

    /// Record not found.
    #[error("{entity} not found: {id}")]
    NotFound {
        /// The type of entity that was not found.
        entity: &'static str,
        /// The identifier of the entity.
        id: String,
    },

    /// Insufficient credits for deduction.
    #[error("insufficient credits: balance={balance}, required={required}")]
    InsufficientCredits {
        /// Current balance in cents.
        balance: i64,
        /// Required amount in cents.
        required: i64,
    },

    /// Duplicate event (idempotency check failed).
    #[error("duplicate event: {event_id}")]
    DuplicateEvent {
        /// The event ID that was duplicated.
        event_id: String,
    },

    /// A credit must be positive and a usage cost must not be negative.
    #[error("invalid amount: {amount_cents} cents for {operation}")]
    InvalidAmount {
        /// What was asked for, such as `credit`.
        operation: &'static str,
        /// The rejected amount.
        amount_cents: i64,
    },

    /// The account has ledger rows, which are kept for the audit trail,
    /// so it can't be deleted.
    #[error("account {user_id} has transaction history and can't be deleted")]
    HasHistory {
        /// The account's user ID.
        user_id: String,
    },
}

impl StoreError {
    /// A `map_err` adapter naming the operation a query belonged to.
    pub(crate) fn db(op: &'static str) -> impl FnOnce(sqlx::Error) -> Self {
        move |source| Self::Database { op, source }
    }
}
