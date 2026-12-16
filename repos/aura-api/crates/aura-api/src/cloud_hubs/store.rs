//! [`Makings`]: each user's [`Making`], one row of aura-db's
//! `keyed_rows` per user and org under table code [`CLOUD_HUB_MAKES`]
//! (listed in [`aura_db::ASSIGNED`]), key = the user's id, written by
//! aura-api ([`HUB_WRITER`]). One key per user is one hub being made per
//! user; row-level security keeps every other tenant's row out of reach.

use super::making::Making;
use crate::hubs::HUB_WRITER;
use async_trait::async_trait;
use aura_db::{DbError, KeyedRow, PgPool, Table, Tenant, TenantTx, Uuid};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The table of cloud hubs being made.
pub const CLOUD_HUB_MAKES: Table = Table::new(56, "cloud_hub_makes");

/// The [`Making`] rows of a signed-in caller's tenant.
#[async_trait]
pub trait Makings: Send + Sync {
    /// Attach a non-secret assignment once to this exact reservation.
    async fn attach_recovery(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
        receipt: &str,
    ) -> Result<bool, DbError>;
    /// Never read a receipt outside its generation.
    async fn read_recovery(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
    ) -> Result<Option<String>, DbError>;
    /// Read the account image reservation, independent of hub creation.
    async fn account_vm(&self, tenant: Tenant) -> Result<Option<(String, String)>, DbError>;
    /// Commit exclusive capacity before dispatching a create.
    async fn reserve_vm(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
    ) -> Result<bool, DbError>;
    /// Release only a confirmed destroyed generation.
    async fn release_vm(&self, tenant: Tenant, generation: &str) -> Result<(), DbError>;

    /// The tenant's, if any.
    async fn get(&self, tenant: Tenant) -> Result<Option<Making>, DbError>;

    /// Keep `making` as the tenant's.
    async fn put(&self, tenant: Tenant, making: &Making) -> Result<(), DbError>;
}

/// [`Makings`] in Postgres.
pub struct PgMakings {
    pool: PgPool,
}

impl PgMakings {
    /// Serve from `pool`.
    #[must_use]
    pub const fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

#[async_trait]
impl Makings for PgMakings {
    async fn attach_recovery(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
        receipt: &str,
    ) -> Result<bool, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let attached = aura_db::attach_recovery(&mut tx, name, generation, receipt).await?;
        tx.commit().await?;
        Ok(attached)
    }
    async fn read_recovery(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
    ) -> Result<Option<String>, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        aura_db::read_recovery(&mut tx, name, generation).await
    }
    async fn account_vm(&self, tenant: Tenant) -> Result<Option<(String, String)>, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        aura_db::account_vm(&mut tx).await
    }
    async fn reserve_vm(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
    ) -> Result<bool, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let reserved = aura_db::reserve_vm(&mut tx, name, generation).await?;
        tx.commit().await?;
        Ok(reserved)
    }
    async fn release_vm(&self, tenant: Tenant, generation: &str) -> Result<(), DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        aura_db::release_vm(&mut tx, generation).await?;
        tx.commit().await
    }

    async fn get(&self, tenant: Tenant) -> Result<Option<Making>, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let rows = aura_db::keyed_rows(&mut tx, HUB_WRITER, CLOUD_HUB_MAKES).await?;
        Ok(rows
            .into_iter()
            .find(|row| row.key == tenant.user_id.as_bytes())
            .and_then(|row| {
                serde_json::from_slice(&row.body)
                    .map_err(|error| tracing::warn!(%error, "a cloud hub row doesn't read"))
                    .ok()
            }))
    }

    async fn put(&self, tenant: Tenant, making: &Making) -> Result<(), DbError> {
        let body = serde_json::to_vec(making).map_err(|e| DbError::Query {
            what: "encode a cloud hub row",
            target: CLOUD_HUB_MAKES.name().to_string(),
            why: e.to_string(),
        })?;
        let row = KeyedRow {
            key: tenant.user_id.as_bytes().to_vec(),
            digest: Sha256::digest(&body).to_vec(),
            body,
        };
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        aura_db::put_keyed(&mut tx, HUB_WRITER, CLOUD_HUB_MAKES, &[row]).await?;
        tx.commit().await
    }
}

/// [`Makings`] in memory, for tests that run without Postgres.
#[doc(hidden)]
#[derive(Default)]
pub struct MemoryMakings {
    fail_release: std::sync::atomic::AtomicBool,
    reservations: Mutex<BTreeMap<Uuid, Reservation>>,
    rows: Mutex<BTreeMap<(Uuid, Uuid), Making>>,
}

struct Reservation {
    org: Uuid,
    name: String,
    generation: String,
    receipt: Option<String>,
}
impl Reservation {
    fn matches(&self, tenant: Tenant, name: &str, generation: &str) -> bool {
        self.org == tenant.org_id && self.name == name && self.generation == generation
    }
}
impl MemoryMakings {
    /// Fail one release before changing the in-memory reservation.
    pub fn fail_next_release(&self) {
        self.fail_release
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn locked(&self) -> MutexGuard<'_, BTreeMap<(Uuid, Uuid), Making>> {
        // Every write is one insert: a panic leaves whole rows.
        self.rows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl Makings for MemoryMakings {
    async fn attach_recovery(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
        receipt: &str,
    ) -> Result<bool, DbError> {
        let mut rows = self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(row) = rows
            .get_mut(&tenant.user_id)
            .filter(|r| r.matches(tenant, name, generation) && r.receipt.is_none())
        else {
            return Ok(false);
        };
        row.receipt = Some(receipt.into());
        Ok(true)
    }
    async fn read_recovery(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
    ) -> Result<Option<String>, DbError> {
        let rows = self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        Ok(rows
            .get(&tenant.user_id)
            .filter(|r| r.matches(tenant, name, generation))
            .and_then(|r| r.receipt.clone()))
    }
    async fn account_vm(&self, tenant: Tenant) -> Result<Option<(String, String)>, DbError> {
        Ok(self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&tenant.user_id)
            .filter(|r| r.org == tenant.org_id)
            .map(|r| (r.name.clone(), r.generation.clone())))
    }
    async fn reserve_vm(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
    ) -> Result<bool, DbError> {
        let mut rows = self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if rows.contains_key(&tenant.user_id) || rows.values().any(|r| r.name == name) {
            return Ok(false);
        }
        rows.insert(
            tenant.user_id,
            Reservation {
                org: tenant.org_id,
                name: name.into(),
                generation: generation.into(),
                receipt: None,
            },
        );
        Ok(true)
    }
    async fn release_vm(&self, tenant: Tenant, generation: &str) -> Result<(), DbError> {
        let mut rows = self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if self
            .fail_release
            .swap(false, std::sync::atomic::Ordering::Relaxed)
        {
            return Err(DbError::Query {
                what: "release VM",
                target: "private target".into(),
                why: "private database detail".into(),
            });
        }
        if rows
            .get(&tenant.user_id)
            .is_some_and(|r| r.org == tenant.org_id && r.generation == generation)
        {
            rows.remove(&tenant.user_id);
        }
        Ok(())
    }

    async fn get(&self, tenant: Tenant) -> Result<Option<Making>, DbError> {
        Ok(self.locked().get(&(tenant.org_id, tenant.user_id)).cloned())
    }

    async fn put(&self, tenant: Tenant, making: &Making) -> Result<(), DbError> {
        self.locked()
            .insert((tenant.org_id, tenant.user_id), making.clone());
        Ok(())
    }
}
