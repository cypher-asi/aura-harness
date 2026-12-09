//! [`Accounts`]: the database requests aura-api serves, over aura-db.
//!
//! A trait, so routes are tested without Postgres; [`PgAccounts`] is the
//! real one. Every call is bounded by aura-db's acquire and statement
//! timeouts (`AURA_DB_*`), set on the pool.

use crate::auth::ZosUserId;
use async_trait::async_trait;
use aura_db::{DbConfig, DbError, PgPool, Tenant};

/// The account data a signed-in caller reaches.
#[async_trait]
pub trait Accounts: Send + Sync {
    /// The caller's tenant: their personal org, made on their first
    /// sign-in (docs/postgres-migration.md, D5).
    async fn sign_in(&self, user: &ZosUserId) -> Result<Tenant, DbError>;

    /// The caller's tenant if they have signed in before; writes nothing.
    async fn find(&self, user: &ZosUserId) -> Result<Option<Tenant>, DbError>;

    /// Whether the database answers, for the readiness check.
    async fn ping(&self) -> Result<(), DbError>;
}

/// [`Accounts`] in Postgres, through aura-db.
pub struct PgAccounts {
    pool: PgPool,
    config: DbConfig,
}

impl PgAccounts {
    /// Serve from `pool`, which `config` made.
    #[must_use]
    pub const fn new(pool: PgPool, config: DbConfig) -> Self {
        Self { pool, config }
    }
}

#[async_trait]
impl Accounts for PgAccounts {
    async fn sign_in(&self, user: &ZosUserId) -> Result<Tenant, DbError> {
        aura_db::ensure_personal_org(&self.pool, user.as_str()).await
    }

    async fn find(&self, user: &ZosUserId) -> Result<Option<Tenant>, DbError> {
        aura_db::find_personal_org(&self.pool, user.as_str()).await
    }

    async fn ping(&self) -> Result<(), DbError> {
        aura_db::check(&self.pool, &self.config).await.map(|_| ())
    }
}
