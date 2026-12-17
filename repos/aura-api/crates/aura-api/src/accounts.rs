//! [`Accounts`]: the database requests aura-api serves, over aura-db.
//!
//! A trait, so routes are tested without Postgres; [`PgAccounts`] is the
//! real one. Every call is bounded by aura-db's acquire and statement
//! timeouts (`AURA_DB_*`), set on the pool.
//!
//! # The role must obey row-level security
//!
//! aura-db's tenancy has two layers: every query is scoped to the
//! caller's org, and row-level security backs that up. A superuser or a
//! `BYPASSRLS` role skips the second layer, so a bug in the first would
//! reach every user's rows. [`PgAccounts`] reads the pool's role once per
//! process, before the first request it serves, and reports it at
//! `/health/ready`. Under [`RlsPolicy::Refuse`] it serves nothing while
//! the role bypasses RLS (`docs/cloud-isolation.md`, I1).

use crate::auth::ZosUserId;
use crate::schema::Schema;
use async_trait::async_trait;
use aura_db::{DbConfig, DbError, PgPool, Tenant};
use std::sync::Arc;
use tokio::sync::OnceCell;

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

    /// Whether the database role skips row-level security (a superuser
    /// or `BYPASSRLS`), for the readiness check; `None` when this store
    /// has no role to ask about.
    async fn bypasses_rls(&self) -> Result<Option<bool>, DbError> {
        Ok(None)
    }

    /// The schema version this process applied, once it has; `None` when
    /// this store keeps no schema (launch preflight then assumes the
    /// migrations embedded in this build).
    async fn schema_version(&self) -> Option<i64> {
        None
    }
}

/// What aura-api does when its database role bypasses row-level security.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RlsPolicy {
    /// Log an error and report it at `/health/ready`, but serve.
    Warn,
    /// Serve no request that reaches the database: tenancy would rest on
    /// the app's scoping alone.
    Refuse,
}

/// The policy aura-api runs with.
pub const RLS_POLICY: RlsPolicy = RlsPolicy::Warn;

/// What a role that bypasses RLS gets under `policy`.
///
/// # Errors
/// [`DbError::Query`] (`what` = [`ROLE_CHECK`]) when the role bypasses
/// RLS and `policy` refuses it.
pub fn judge_role(bypasses_rls: bool, policy: RlsPolicy) -> Result<(), DbError> {
    if bypasses_rls && policy == RlsPolicy::Refuse {
        return Err(DbError::Query {
            what: ROLE_CHECK,
            target: "the database role".to_string(),
            why: "it is a superuser or has BYPASSRLS, so row-level security would not apply"
                .to_string(),
        });
    }
    Ok(())
}

/// The step a role that bypasses RLS fails at.
pub const ROLE_CHECK: &str = "check the role obeys row-level security";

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
    policy: RlsPolicy,
    bypasses_rls: OnceCell<bool>,
}

impl PgAccounts {
    /// Serve from `pool`, which `config` made, with `schema` applied to
    /// its database before the first request, and `policy` for a role
    /// that bypasses RLS.
    #[must_use]
    pub const fn new(
        pool: PgPool,
        config: DbConfig,
        schema: Arc<Schema>,
        policy: RlsPolicy,
    ) -> Self {
        Self {
            pool,
            config,
            schema,
            policy,
            bypasses_rls: OnceCell::const_new(),
        }
    }

    /// Whether the pool's role bypasses RLS, read once per process; a
    /// failed read is tried again next time.
    async fn role_bypasses_rls(&self) -> Result<bool, DbError> {
        self.bypasses_rls
            .get_or_try_init(|| async {
                let bypasses = aura_db::check(&self.pool, &self.config).await?.bypasses_rls;
                if bypasses {
                    tracing::error!(
                        policy = ?self.policy,
                        "aura-api's database role bypasses row-level security; \
                         make it a role without SUPERUSER or BYPASSRLS"
                    );
                }
                Ok(bypasses)
            })
            .await
            .copied()
    }

    /// The schema applied and the role judged: what every request needs
    /// before it reaches the database.
    ///
    /// # Errors
    /// The schema's, the role check's, or [`judge_role`]'s refusal.
    pub async fn ready(&self) -> Result<(), DbError> {
        self.schema.ensure().await?;
        judge_role(self.role_bypasses_rls().await?, self.policy)
    }
}

#[async_trait]
impl Accounts for PgAccounts {
    async fn schema_version(&self) -> Option<i64> {
        self.schema.ensure().await.ok()?;
        self.schema.applied()
    }

    async fn sign_in(&self, user: &ZosUserId) -> Result<Tenant, DbError> {
        self.ready().await?;
        aura_db::ensure_personal_org(&self.pool, user.as_str()).await
    }

    async fn find(&self, user: &ZosUserId) -> Result<Option<Tenant>, DbError> {
        self.ready().await?;
        aura_db::find_personal_org(&self.pool, user.as_str()).await
    }

    async fn ping(&self) -> Result<(), DbError> {
        aura_db::check(&self.pool, &self.config).await.map(|_| ())
    }

    async fn check_sign_in(&self) -> Result<(), DbError> {
        self.ready().await?;
        aura_db::find_personal_org(&self.pool, PROBE_USER)
            .await
            .map(|_| ())
    }

    async fn bypasses_rls(&self) -> Result<Option<bool>, DbError> {
        self.role_bypasses_rls().await.map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_role_that_bypasses_rls_is_refused_only_under_refuse() {
        assert!(judge_role(false, RlsPolicy::Refuse).is_ok());
        assert!(judge_role(false, RlsPolicy::Warn).is_ok());
        assert!(judge_role(true, RlsPolicy::Warn).is_ok());
        let refused = judge_role(true, RlsPolicy::Refuse).unwrap_err();
        assert!(
            matches!(refused, DbError::Query { what, .. } if what == ROLE_CHECK),
            "{refused}"
        );
    }
}
