//! [`Accounts`]: the database requests aura-api serves, over aura-db.
//!
//! A trait, so routes are tested without Postgres; [`PgAccounts`] is the
//! real one. Every call is bounded by aura-db's acquire and statement
//! timeouts (`AURA_DB_*`), set on the pool.

use crate::auth::ZosUserId;
use crate::schema::Schema;
use async_trait::async_trait;
use aura_db::{DbConfig, DbError, PgPool, Tenant};
use std::sync::Arc;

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

    /// Whether a sign-in's queries run (aura-db's schema is there and the
    /// role may use it), for the readiness check: a read-only look-up of
    /// a user nobody is, rolled back.
    async fn check_sign_in(&self) -> Result<(), DbError> {
        Ok(())
    }
}

/// The user id the readiness check looks up: never a ZID identity id
/// (those are UUIDs), so it finds nobody.
const PROBE_USER: &str = "aura-api-readiness-probe";

/// [`Accounts`] in Postgres, through aura-db. Every call but
/// [`Accounts::ping`] first makes sure aura-db's schema is applied
/// ([`Schema::ensure`]).
pub struct PgAccounts {
    pool: PgPool,
    config: DbConfig,
    schema: Arc<Schema>,
}

impl PgAccounts {
    /// Serve from `pool`, which `config` made, with `schema` applied to
    /// its database before the first request.
    #[must_use]
    pub const fn new(pool: PgPool, config: DbConfig, schema: Arc<Schema>) -> Self {
        Self {
            pool,
            config,
            schema,
        }
    }
}

#[async_trait]
impl Accounts for PgAccounts {
    async fn sign_in(&self, user: &ZosUserId) -> Result<Tenant, DbError> {
        self.schema.ensure().await?;
        aura_db::ensure_personal_org(&self.pool, user.as_str()).await
    }

    async fn find(&self, user: &ZosUserId) -> Result<Option<Tenant>, DbError> {
        self.schema.ensure().await?;
        aura_db::find_personal_org(&self.pool, user.as_str()).await
    }

    async fn ping(&self) -> Result<(), DbError> {
        aura_db::check(&self.pool, &self.config).await.map(|_| ())
    }

    async fn check_sign_in(&self) -> Result<(), DbError> {
        self.schema.ensure().await?;
        aura_db::find_personal_org(&self.pool, PROBE_USER)
            .await
            .map(|_| ())
    }
}
