//! [`Schema`]: aura-db's tables, applied by aura-api itself.
//!
//! Every database request starts in [`crate::accounts::PgAccounts`],
//! which calls [`Schema::ensure`] first. The first call in a process runs
//! aura-db's migrations; later calls cost nothing.
//!
//! # Invariants
//!
//! - Migrations run over one direct connection
//!   ([`crate::config::Config::migrations`]), never through a
//!   transaction-mode pooler, so sqlx's advisory lock keeps two
//!   instances from applying the same migration at once.
//! - A failure is not remembered: the next call tries again, so a
//!   database that was briefly down doesn't leave an instance without a
//!   schema check for its lifetime.
//! - Migrations already applied are never run again, and one whose file
//!   changed after it was applied fails (sqlx compares checksums).

use aura_db::{DbConfig, DbError};
use tokio::sync::OnceCell;

/// aura-db's schema in one database, applied at most once per process.
#[derive(Debug)]
pub struct Schema {
    database: DbConfig,
    applied: OnceCell<i64>,
}

impl Schema {
    /// The schema of `database`, a direct connection; nothing runs yet.
    #[must_use]
    pub fn new(database: DbConfig) -> Self {
        Self {
            database,
            applied: OnceCell::new(),
        }
    }

    /// The latest version applied by this process, once [`Self::ensure`]
    /// has run.
    #[must_use]
    pub fn applied(&self) -> Option<i64> {
        self.applied.get().copied()
    }

    /// Apply every migration the database lacks, the first time it is
    /// called in this process; then return at once. Concurrent first
    /// callers wait for the one run.
    ///
    /// # Errors
    /// [`DbError::Query`] (`what` = `migrate`) when a migration fails or
    /// the database can't be reached; the next call tries again.
    pub async fn ensure(&self) -> Result<(), DbError> {
        self.applied
            .get_or_try_init(|| apply(&self.database))
            .await
            .map(|_| ())
    }
}

/// Run the migrations over a pool of one connection, then close it.
async fn apply(database: &DbConfig) -> Result<i64, DbError> {
    let pool = aura_db::connect_lazy(database);
    let result = aura_db::migrate(&pool).await;
    pool.close().await;
    if let Ok(version) = &result {
        tracing::info!(
            version,
            database = %database.url.redacted(),
            "aura-db's schema is applied"
        );
    }
    result
}
