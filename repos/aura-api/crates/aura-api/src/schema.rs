//! [`Schema`]: aura-db's schema, brought up to date by aura-api itself the
//! first time a request needs the database.
//!
//! Nobody has to run `aura db migrate` against the deployment's database:
//! the first database request on each instance runs
//! [`aura_db::migrate_serialized`], which reads what is applied and, only
//! when something is missing, applies it under a transaction-scoped
//! advisory lock, so concurrent cold starts apply each migration once.
//!
//! # Invariants
//!
//! - Only aura-db's own migrations run; nothing else changes the schema.
//! - Success is remembered for the instance's life; a failure is not, so
//!   the next request tries again (after the user fixes the role, say).
//! - Requests in one instance that arrive together wait for one run.

use aura_db::{DbError, PgPool, SchemaState};
use tokio::sync::OnceCell;

/// The database's schema, checked once per instance.
pub struct Schema {
    pool: PgPool,
    checked: OnceCell<()>,
}

impl Schema {
    /// The schema of `pool`'s database, not checked yet.
    #[must_use]
    pub fn new(pool: PgPool) -> Self {
        Self {
            pool,
            checked: OnceCell::new(),
        }
    }

    /// Up to date, applying aura-db's migrations it lacks the first time.
    ///
    /// # Errors
    /// As [`aura_db::migrate_serialized`]: `what` is
    /// [`aura_db::NO_CREATE_PRIVILEGE`] when the role may not create the
    /// tables.
    pub async fn ensure(&self) -> Result<(), DbError> {
        self.checked
            .get_or_try_init(|| async {
                match aura_db::migrate_serialized(&self.pool).await? {
                    SchemaState::Current => {}
                    SchemaState::Migrated { applied } => {
                        tracing::info!(applied, "applied aura-db's migrations");
                    }
                    SchemaState::Unverified => tracing::warn!(
                        "can't read the applied migrations: the database's owner keeps the \
                         schema up to date"
                    ),
                }
                Ok(())
            })
            .await?;
        Ok(())
    }
}
