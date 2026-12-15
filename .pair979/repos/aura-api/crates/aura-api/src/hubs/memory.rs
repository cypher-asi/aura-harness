//! [`MemoryHubs`]: hubs in memory, for tests that run without Postgres.

use super::{HubRecord, Hubs};
use async_trait::async_trait;
use aura_db::{DbError, Tenant, Uuid};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// [`Hubs`] in memory, one per org and user as the database keeps them.
#[doc(hidden)]
#[derive(Default)]
pub struct MemoryHubs {
    rows: Mutex<BTreeMap<(Uuid, Uuid), HubRecord>>,
}

impl MemoryHubs {
    fn locked(&self) -> MutexGuard<'_, BTreeMap<(Uuid, Uuid), HubRecord>> {
        // Every write is one insert or remove: a panic leaves whole rows.
        self.rows.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[async_trait]
impl Hubs for MemoryHubs {
    async fn get(&self, tenant: Tenant) -> Result<Option<HubRecord>, DbError> {
        Ok(self.locked().get(&(tenant.org_id, tenant.user_id)).cloned())
    }

    async fn put(&self, tenant: Tenant, record: &HubRecord) -> Result<(), DbError> {
        self.locked()
            .insert((tenant.org_id, tenant.user_id), record.clone());
        Ok(())
    }

    async fn delete(&self, tenant: Tenant) -> Result<(), DbError> {
        self.locked().remove(&(tenant.org_id, tenant.user_id));
        Ok(())
    }
}
