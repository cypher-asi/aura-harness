//! Hub grants: a user's consent that one hub, holding one key, may
//! exchange assertions for hub tokens. Kept in aura-db's `keyed_rows`:
//!
//! | Code | Table | Key | Body |
//! |---|---|---|---|
//! | [`HUB_GRANTS`] (53) | `hub_grants` | the hub's id | the [`Grant`] as JSON |
//! | [`HUB_JTIS`] (54) | `hub_jtis` | SHA-256 of an assertion's `jti` | when it may be forgotten |
//! | [`HUB_AUDIT`] (55) | `hub_audit` | a UUIDv7 | the [`AuditEvent`] as JSON |
//!
//! Every row is written by aura-api ([`crate::hubs::HUB_WRITER`]) in the
//! user's tenant, so row-level security keeps it in their org; a grant
//! also names its user, which every check compares, since `keyed_rows`
//! is separated by org only.
//!
//! # Invariants
//!
//! - A grant holds the hub's **public** key and its thumbprint; nothing
//!   stored here is a bearer secret.
//! - A revoked or expired grant is never live again; a new grant (a fresh
//!   sign-in) replaces it.
//! - An assertion's `jti` is spent at most once while it could still be
//!   accepted; spent ones are pruned as later ones are spent.
//! - Audit rows older than [`AUDIT_KEEP_MS`] are pruned when a grant
//!   changes.

mod memory;

pub use memory::MemoryHubGrants;

use super::jose::Jwk;
use crate::hubs::HUB_WRITER;
use async_trait::async_trait;
use aura_db::{DbError, KeyedRow, PgPool, Table, Tenant, TenantTx, Uuid};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The table of hub grants.
pub const HUB_GRANTS: Table = Table::new(53, "hub_grants");
/// The table of spent assertion `jti`s.
pub const HUB_JTIS: Table = Table::new(54, "hub_jtis");
/// The table of grant and exchange events.
pub const HUB_AUDIT: Table = Table::new(55, "hub_audit");

/// How long a grant lasts from when it is made or extended: 90 days.
pub const GRANT_MS: i64 = 90 * DAY_MS;
/// A grant with this little left may be extended: 30 days.
pub const EXTEND_WITHIN_MS: i64 = 30 * DAY_MS;
/// How long audit rows are kept: 90 days.
pub const AUDIT_KEEP_MS: i64 = 90 * DAY_MS;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// One hub's grant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Grant {
    pub hub_id: Uuid,
    /// The user who made it, a ZID identity id.
    pub user: String,
    /// The hub's Ed25519 public key, and its RFC 7638 thumbprint.
    pub public_key: Jwk,
    pub jkt: String,
    pub scopes: Vec<String>,
    /// The ZID session that made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub created_at_ms: i64,
    pub expires_at_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revoked_at_ms: Option<i64>,
}

impl Grant {
    /// Whether it may be used at `now_ms`: not revoked, not expired.
    #[must_use]
    pub const fn is_live(&self, now_ms: i64) -> bool {
        self.revoked_at_ms.is_none() && now_ms < self.expires_at_ms
    }

    /// Whether it is live at `now_ms` and its expiry is near enough to
    /// extend.
    #[must_use]
    pub const fn may_extend(&self, now_ms: i64) -> bool {
        self.is_live(now_ms) && self.expires_at_ms - now_ms <= EXTEND_WITHIN_MS
    }
}

/// What happened to a grant, for the audit rows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEvent {
    pub at_ms: i64,
    /// `grant.created`, `grant.extended`, `grant.revoked` or
    /// `token.issued`.
    pub event: String,
    pub hub_id: Uuid,
    /// The ZID session that did it, for a device's request.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// The grant rows of a tenant.
#[async_trait]
pub trait HubGrants: Send + Sync {
    /// The grant of `hub_id`, live or not.
    async fn get(&self, tenant: Tenant, hub_id: Uuid) -> Result<Option<Grant>, DbError>;

    /// Keep `grant` as its hub's.
    async fn put(&self, tenant: Tenant, grant: &Grant) -> Result<(), DbError>;

    /// Replace a grant only if the checked version is still current.
    /// A stale extension or delegation must not undo a revocation.
    async fn replace(&self, tenant: Tenant, checked: &Grant, next: &Grant)
        -> Result<bool, DbError>;

    /// Spend `jti`, to be remembered until `until_ms`: `false` when it was
    /// already spent and isn't forgotten yet at `now_ms`.
    async fn spend(
        &self,
        tenant: Tenant,
        jti: &str,
        now_ms: i64,
        until_ms: i64,
    ) -> Result<bool, DbError>;

    /// Keep `event` in the audit rows, pruning old ones when `prune`.
    async fn audit(&self, tenant: Tenant, event: &AuditEvent, prune: bool) -> Result<(), DbError>;
}

/// [`HubGrants`] in Postgres, through aura-db's keyed rows.
pub struct PgHubGrants {
    pool: PgPool,
}

impl PgHubGrants {
    /// Serve from `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl HubGrants for PgHubGrants {
    async fn get(&self, tenant: Tenant, hub_id: Uuid) -> Result<Option<Grant>, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let rows = aura_db::keyed_rows(&mut tx, HUB_WRITER, HUB_GRANTS).await?;
        Ok(rows
            .into_iter()
            .find(|row| row.key == hub_id.as_bytes())
            .and_then(|row| serde_json::from_slice(&row.body).ok()))
    }

    async fn put(&self, tenant: Tenant, grant: &Grant) -> Result<(), DbError> {
        let row = json_row(grant.hub_id.as_bytes().to_vec(), grant, "hub_grants")?;
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        aura_db::put_keyed(&mut tx, HUB_WRITER, HUB_GRANTS, &[row]).await?;
        tx.commit().await
    }

    async fn replace(
        &self,
        tenant: Tenant,
        checked: &Grant,
        next: &Grant,
    ) -> Result<bool, DbError> {
        let row = json_row(next.hub_id.as_bytes().to_vec(), next, "hub_grants")?;
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let stored = aura_db::lock_keyed(&mut tx, HUB_WRITER, HUB_GRANTS, &row.key).await?;
        let current = stored.and_then(|body| serde_json::from_slice::<Grant>(&body).ok());
        if current.as_ref() != Some(checked) || checked.hub_id != next.hub_id {
            return Ok(false);
        }
        aura_db::put_keyed(&mut tx, HUB_WRITER, HUB_GRANTS, &[row]).await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn spend(
        &self,
        tenant: Tenant,
        jti: &str,
        now_ms: i64,
        until_ms: i64,
    ) -> Result<bool, DbError> {
        let key = Sha256::digest(jti.as_bytes()).to_vec();
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let rows = aura_db::keyed_rows(&mut tx, HUB_WRITER, HUB_JTIS).await?;
        let (gone, kept): (Vec<KeyedRow>, Vec<KeyedRow>) = rows
            .into_iter()
            .partition(|row| forget_at(&row.body).is_none_or(|at| at <= now_ms));
        if kept.iter().any(|row| row.key == key) {
            return Ok(false);
        }
        let gone: Vec<Vec<u8>> = gone.into_iter().map(|row| row.key).collect();
        aura_db::delete_keyed(&mut tx, HUB_WRITER, HUB_JTIS, &gone).await?;
        let row = json_row(key, &until_ms, "hub_jtis")?;
        aura_db::put_keyed(&mut tx, HUB_WRITER, HUB_JTIS, &[row]).await?;
        tx.commit().await?;
        Ok(true)
    }

    async fn audit(&self, tenant: Tenant, event: &AuditEvent, prune: bool) -> Result<(), DbError> {
        let row = json_row(Uuid::now_v7().as_bytes().to_vec(), event, "hub_audit")?;
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        if prune {
            let digests = aura_db::keyed_digests(&mut tx, HUB_WRITER, HUB_AUDIT).await?;
            let old: Vec<Vec<u8>> = digests
                .into_iter()
                .map(|(key, _)| key)
                .filter(|key| key_ms(key).is_some_and(|ms| ms < event.at_ms - AUDIT_KEEP_MS))
                .collect();
            aura_db::delete_keyed(&mut tx, HUB_WRITER, HUB_AUDIT, &old).await?;
        }
        aura_db::put_keyed(&mut tx, HUB_WRITER, HUB_AUDIT, &[row]).await?;
        tx.commit().await
    }
}

/// A keyed row of `value` as JSON under `key`, with its SHA-256.
fn json_row<T: Serialize>(key: Vec<u8>, value: &T, table: &str) -> Result<KeyedRow, DbError> {
    let body = serde_json::to_vec(value).map_err(|e| DbError::Query {
        what: "encode a hub grant row",
        target: table.to_string(),
        why: e.to_string(),
    })?;
    Ok(KeyedRow {
        key,
        digest: Sha256::digest(&body).to_vec(),
        body,
    })
}

/// When a spent `jti`'s row may be forgotten.
fn forget_at(body: &[u8]) -> Option<i64> {
    serde_json::from_slice(body).ok()
}

/// The time, in ms, a UUIDv7 key was made at.
fn key_ms(key: &[u8]) -> Option<i64> {
    let uuid = Uuid::from_slice(key).ok()?;
    let (secs, nanos) = uuid.get_timestamp()?.to_unix();
    i64::try_from(secs)
        .ok()?
        .checked_mul(1000)?
        .checked_add(i64::from(nanos / 1_000_000))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grant(expires_at_ms: i64, revoked_at_ms: Option<i64>) -> Grant {
        Grant {
            hub_id: Uuid::from_u128(1),
            user: "u".into(),
            public_key: Jwk {
                kty: "OKP".into(),
                crv: "Ed25519".into(),
                x: "x".into(),
            },
            jkt: "t".into(),
            scopes: vec!["hub:self".into()],
            session_id: None,
            created_at_ms: 0,
            expires_at_ms,
            revoked_at_ms,
        }
    }

    #[test]
    fn a_grant_is_live_until_it_expires_or_is_revoked() {
        assert!(grant(10, None).is_live(9));
        assert!(!grant(10, None).is_live(10));
        assert!(!grant(10, Some(5)).is_live(1));
    }

    #[test]
    fn a_grant_may_be_extended_only_near_its_end() {
        let end = GRANT_MS;
        assert!(!grant(end, None).may_extend(0));
        assert!(grant(end, None).may_extend(end - EXTEND_WITHIN_MS));
        assert!(!grant(end, Some(1)).may_extend(end - 1));
    }

    #[test]
    fn rows_round_trip_and_the_codes_are_assigned() {
        let row = json_row(vec![1], &grant(1, None), "t").unwrap();
        let back: Grant = serde_json::from_slice(&row.body).unwrap();
        assert_eq!(back, grant(1, None));
        for table in [HUB_GRANTS, HUB_JTIS, HUB_AUDIT] {
            assert!(aura_db::ASSIGNED.contains(&(table.code(), table.name())));
        }
        let key = Uuid::now_v7();
        assert!(key_ms(key.as_bytes()).is_some_and(|ms| ms > 1_700_000_000_000));
        assert_eq!(forget_at(b"42"), Some(42));
    }
}
