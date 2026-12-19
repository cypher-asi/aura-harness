//! [`Makings`]: each user's [`Making`], one row of aura-db's
//! `keyed_rows` per user and org under table code [`CLOUD_HUB_MAKES`]
//! (listed in [`aura_db::ASSIGNED`]), key = the user's id, written by
//! aura-api ([`HUB_WRITER`]). One key per user is one hub being made per
//! user; row-level security keeps every other tenant's row out of reach.

use super::making::Making;
use crate::hubs::HUB_WRITER;
use async_trait::async_trait;
use aura_db::{DbError, KeyedRow, PgPool, Table, Tenant, TenantTx, Uuid, VmSlot};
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
    /// All reserved machines, whatever their ordinal.
    async fn vm_slots(&self, tenant: Tenant) -> Result<Vec<VmSlot>, DbError>;
    /// Spend authority: any grant lets the account launch. Never a count.
    async fn vm_grants(&self, tenant: Tenant) -> Result<Vec<i16>, DbError>;
    /// Atomic member and ordinal fence; any free ordinal, with no grant.
    async fn reserve_member(&self, tenant: Tenant, slot: &VmSlot) -> Result<bool, DbError>;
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
    async fn vm_slots(&self, tenant: Tenant) -> Result<Vec<VmSlot>, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        aura_db::vm_slots(&mut tx).await
    }
    async fn vm_grants(&self, tenant: Tenant) -> Result<Vec<i16>, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        aura_db::vm_grants(&mut tx).await
    }
    async fn reserve_member(&self, tenant: Tenant, slot: &VmSlot) -> Result<bool, DbError> {
        let mut tx = TenantTx::begin(&self.pool, tenant).await?;
        let won = aura_db::reserve_member(&mut tx, slot).await?;
        tx.commit().await?;
        Ok(won)
    }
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
    reservations: Mutex<BTreeMap<(Uuid, i16), Reservation>>,
    grants: Mutex<BTreeMap<(Uuid, Uuid), Vec<i16>>>,
    rows: Mutex<BTreeMap<(Uuid, Uuid), Making>>,
}

struct Reservation {
    org: Uuid,
    slot: VmSlot,
    receipt: Option<String>,
}
impl Reservation {
    fn matches(&self, tenant: Tenant, name: &str, generation: &str) -> bool {
        self.org == tenant.org_id && self.slot.machine == name && self.slot.generation == generation
    }
}
impl MemoryMakings {
    /// Simulate operator grants in disposable fixtures.
    /// Every tenant with a reservation, for tests that grant a tenant
    /// they did not create.
    #[doc(hidden)]
    pub fn reserved_tenants(&self) -> Vec<Tenant> {
        let rows = self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let mut tenants: Vec<Tenant> = rows
            .iter()
            .map(|(&(user_id, _), r)| Tenant {
                org_id: r.org,
                user_id,
            })
            .collect();
        tenants.dedup();
        tenants
    }

    pub fn grant_slots(&self, tenant: Tenant, slots: Vec<i16>) {
        self.grants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert((tenant.org_id, tenant.user_id), slots);
    }
    fn insert(&self, tenant: Tenant, slot: &VmSlot) -> bool {
        let mut rows = self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if rows.iter().any(|(&(user, n), r)| {
            r.slot.machine == slot.machine
                || user == tenant.user_id
                    && (n == slot.ordinal
                        || r.slot.generation == slot.generation
                        || r.slot
                            .binding
                            .as_ref()
                            .zip(slot.binding.as_ref())
                            .is_some_and(|(old, new)| old.0 == new.0))
        }) {
            return false;
        }
        rows.insert(
            (tenant.user_id, slot.ordinal),
            Reservation {
                org: tenant.org_id,
                slot: slot.clone(),
                receipt: None,
            },
        );
        true
    }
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
    async fn vm_slots(&self, tenant: Tenant) -> Result<Vec<VmSlot>, DbError> {
        Ok(self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|((user, _), r)| *user == tenant.user_id && r.org == tenant.org_id)
            .map(|(_, r)| r.slot.clone())
            .collect())
    }
    async fn vm_grants(&self, tenant: Tenant) -> Result<Vec<i16>, DbError> {
        Ok(self
            .grants
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(tenant.org_id, tenant.user_id))
            .cloned()
            .unwrap_or_default())
    }
    async fn reserve_member(&self, tenant: Tenant, slot: &VmSlot) -> Result<bool, DbError> {
        // Any free ordinal, as aura-db's RESERVE_MEMBER: no grant needed.
        Ok(slot.binding.is_some() && slot.ordinal >= 0 && self.insert(tenant, slot))
    }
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
            .iter_mut()
            .find(|((user, _), r)| *user == tenant.user_id && r.matches(tenant, name, generation))
            .map(|(_, r)| r)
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
            .iter()
            .find(|((user, _), r)| *user == tenant.user_id && r.matches(tenant, name, generation))
            .map(|(_, r)| r)
            .and_then(|r| r.receipt.clone()))
    }
    async fn account_vm(&self, tenant: Tenant) -> Result<Option<(String, String)>, DbError> {
        Ok(self
            .reservations
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&(tenant.user_id, 0))
            .filter(|r| r.org == tenant.org_id)
            .map(|r| (r.slot.machine.clone(), r.slot.generation.clone())))
    }
    async fn reserve_vm(
        &self,
        tenant: Tenant,
        name: &str,
        generation: &str,
    ) -> Result<bool, DbError> {
        Ok(self.insert(
            tenant,
            &VmSlot {
                ordinal: 0,
                machine: name.into(),
                generation: generation.into(),
                binding: None,
            },
        ))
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
        rows.retain(|(user, _), r| {
            *user != tenant.user_id || r.org != tenant.org_id || r.slot.generation != generation
        });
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
