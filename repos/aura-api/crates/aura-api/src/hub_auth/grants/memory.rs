//! [`MemoryHubGrants`]: grants in memory, for tests that run without
//! Postgres.

use super::{AuditEvent, Grant, HubGrants};
use async_trait::async_trait;
use aura_db::{DbError, Tenant, Uuid};
use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};

type Org = Uuid;

/// [`HubGrants`] in memory, by org as the database keeps them.
#[doc(hidden)]
#[derive(Default)]
pub struct MemoryHubGrants {
    grants: Mutex<BTreeMap<(Org, Uuid), Grant>>,
    jtis: Mutex<BTreeMap<(Org, String), i64>>,
    events: Mutex<Vec<(Org, AuditEvent)>>,
}

impl MemoryHubGrants {
    /// Every audit event kept, oldest first.
    #[must_use]
    pub fn events(&self) -> Vec<AuditEvent> {
        lock(&self.events).iter().map(|(_, e)| e.clone()).collect()
    }
}

/// Every write is one insert or push: a panic leaves whole entries.
fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[async_trait]
impl HubGrants for MemoryHubGrants {
    async fn get(&self, tenant: Tenant, hub_id: Uuid) -> Result<Option<Grant>, DbError> {
        Ok(lock(&self.grants).get(&(tenant.org_id, hub_id)).cloned())
    }

    async fn put(&self, tenant: Tenant, grant: &Grant) -> Result<(), DbError> {
        lock(&self.grants).insert((tenant.org_id, grant.hub_id), grant.clone());
        Ok(())
    }

    async fn replace(
        &self,
        tenant: Tenant,
        checked: &Grant,
        next: &Grant,
    ) -> Result<bool, DbError> {
        let mut grants = lock(&self.grants);
        let key = (tenant.org_id, next.hub_id);
        if grants.get(&key) != Some(checked) || next.hub_id != checked.hub_id {
            return Ok(false);
        }
        grants.insert(key, next.clone());
        Ok(true)
    }

    async fn spend(
        &self,
        tenant: Tenant,
        jti: &str,
        now_ms: i64,
        until_ms: i64,
    ) -> Result<bool, DbError> {
        let mut jtis = lock(&self.jtis);
        jtis.retain(|_, until| *until > now_ms);
        let key = (tenant.org_id, jti.to_string());
        if jtis.contains_key(&key) {
            return Ok(false);
        }
        jtis.insert(key, until_ms);
        Ok(true)
    }

    async fn audit(&self, tenant: Tenant, event: &AuditEvent, _prune: bool) -> Result<(), DbError> {
        lock(&self.events).push((tenant.org_id, event.clone()));
        Ok(())
    }
}
