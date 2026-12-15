//! [`MemoryDevices`]: the relay in memory, for tests that run without
//! Postgres.

use super::{command_key, command_of, Devices};
use async_trait::async_trait;
use aura_db::{DbError, Tenant, Uuid};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Rows of one table, by org and key, in key order as Postgres reads
/// them.
type Rows = BTreeMap<(Uuid, Vec<u8>), Vec<u8>>;

/// [`Devices`] in memory, scoped by org as the database scopes it.
#[doc(hidden)]
#[derive(Default)]
pub struct MemoryDevices {
    states: Mutex<Rows>,
    commands: Mutex<Rows>,
}

fn locked(rows: &Mutex<Rows>) -> MutexGuard<'_, Rows> {
    // A test that panicked while holding the lock left whole rows behind:
    // every write is one insert or remove.
    rows.lock().unwrap_or_else(PoisonError::into_inner)
}

#[async_trait]
impl Devices for MemoryDevices {
    async fn states(&self, tenant: Tenant) -> Result<Vec<(Uuid, Vec<u8>)>, DbError> {
        Ok(locked(&self.states)
            .iter()
            .filter(|((org, _), _)| *org == tenant.org_id)
            .filter_map(|((_, key), body)| Some((Uuid::from_slice(key).ok()?, body.clone())))
            .collect())
    }

    async fn known(&self, tenant: Tenant, device: Uuid) -> Result<bool, DbError> {
        let key = (tenant.org_id, device.as_bytes().to_vec());
        Ok(locked(&self.states).contains_key(&key))
    }

    async fn publish(&self, tenant: Tenant, device: Uuid, body: Vec<u8>) -> Result<(), DbError> {
        let key = (tenant.org_id, device.as_bytes().to_vec());
        locked(&self.states).insert(key, body);
        Ok(())
    }

    async fn forget(&self, tenant: Tenant, device: Uuid) -> Result<(), DbError> {
        locked(&self.commands)
            .retain(|(org, key), _| *org != tenant.org_id || command_of(device, key).is_none());
        locked(&self.states).remove(&(tenant.org_id, device.as_bytes().to_vec()));
        Ok(())
    }

    async fn commands(
        &self,
        tenant: Tenant,
        device: Uuid,
    ) -> Result<Vec<(Uuid, Vec<u8>)>, DbError> {
        Ok(locked(&self.commands)
            .iter()
            .filter(|((org, _), _)| *org == tenant.org_id)
            .filter_map(|((_, key), body)| Some((command_of(device, key)?, body.clone())))
            .collect())
    }

    async fn put_command(
        &self,
        tenant: Tenant,
        device: Uuid,
        command: Uuid,
        body: Vec<u8>,
    ) -> Result<(), DbError> {
        let key = (tenant.org_id, command_key(device, command));
        locked(&self.commands).insert(key, body);
        Ok(())
    }

    async fn take_command(
        &self,
        tenant: Tenant,
        device: Uuid,
        command: Uuid,
    ) -> Result<(), DbError> {
        locked(&self.commands).remove(&(tenant.org_id, command_key(device, command)));
        Ok(())
    }
}
