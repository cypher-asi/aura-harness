//! [`MakingsLaunches`]: launch records in memory, with their reservations
//! in a [`Makings`] store, so tests of the launch routes and of the old
//! `/vms` path share `account_vms` rows as production does. Not atomic
//! across the two; only tests use it.

use super::LaunchStores;
use crate::cloud_hubs::Makings;
use async_trait::async_trait;
use aura_db::{Tenant, Uuid, VmSlot};
use aura_launch::record::{Launch, Lease};
use aura_launch::store::{LaunchStore, Reserved, Slot, StoreError};
use aura_launch::wire::{LaunchState, Phase};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

type Records = Arc<Mutex<BTreeMap<Uuid, (Tenant, Launch)>>>;

/// Every tenant's launch records in memory, reservations in `makings`.
pub struct MakingsLaunches {
    makings: Arc<dyn Makings>,
    records: Records,
}

impl MakingsLaunches {
    #[must_use]
    pub fn new(makings: Arc<dyn Makings>) -> Self {
        Self {
            makings,
            records: Records::default(),
        }
    }
}

impl LaunchStores for MakingsLaunches {
    fn for_tenant(&self, tenant: Tenant) -> Arc<dyn LaunchStore> {
        Arc::new(MakingsLaunchStore {
            makings: Arc::clone(&self.makings),
            records: Arc::clone(&self.records),
            tenant,
        })
    }
}

struct MakingsLaunchStore {
    makings: Arc<dyn Makings>,
    records: Records,
    tenant: Tenant,
}

const fn db(what: &'static str) -> impl FnOnce(aura_db::DbError) -> StoreError {
    move |_| StoreError { what }
}

impl MakingsLaunchStore {
    fn records(&self) -> MutexGuard<'_, BTreeMap<Uuid, (Tenant, Launch)>> {
        self.records.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// This tenant's launches.
    fn mine(&self) -> Vec<Launch> {
        self.records()
            .values()
            .filter(|(tenant, _)| *tenant == self.tenant)
            .map(|(_, launch)| launch.clone())
            .collect()
    }

    fn found(&self, key: &str, member: &str) -> Option<Launch> {
        let mine = self.mine();
        let by_key = mine.iter().find(|l| l.key == key).cloned();
        by_key.or_else(|| {
            mine.into_iter()
                .find(|l| l.member == member && !l.state.is_terminal())
        })
    }
}

#[async_trait]
impl LaunchStore for MakingsLaunchStore {
    async fn find(&self, key: &str, member: &str) -> Result<Option<Launch>, StoreError> {
        Ok(self.found(key, member))
    }

    async fn reserve(&self, launch: &Launch) -> Result<Reserved, StoreError> {
        if let Some(found) = self.found(&launch.key, &launch.member) {
            return Ok(Reserved::Existing(found));
        }
        let slot = VmSlot {
            ordinal: super::row::ordinal(launch.ordinal)?,
            machine: launch.machine.clone(),
            generation: launch.generation.clone(),
            binding: Some((launch.member.clone(), launch.install.clone())),
        };
        let won = self
            .makings
            .reserve_member(self.tenant, &slot)
            .await
            .map_err(db("reserve a launch"))?;
        if !won {
            return Ok(Reserved::SlotTaken);
        }
        self.records()
            .insert(launch.id, (self.tenant, launch.clone()));
        Ok(Reserved::Created(launch.clone()))
    }

    async fn get(&self, id: Uuid) -> Result<Option<Launch>, StoreError> {
        Ok(self.mine().into_iter().find(|l| l.id == id))
    }

    async fn lease(
        &self,
        id: Uuid,
        owner: &str,
        now_ms: i64,
        until_ms: i64,
    ) -> Result<Option<Launch>, StoreError> {
        let mut records = self.records();
        let Some((tenant, launch)) = records.get_mut(&id) else {
            return Ok(None);
        };
        let free = launch.lease.as_ref().is_none_or(|lease| {
            lease.owner.is_empty() || lease.owner == owner || lease.until_ms < now_ms
        });
        if *tenant != self.tenant || launch.state.is_terminal() || !free {
            return Ok(None);
        }
        launch.lease = Some(Lease {
            owner: owner.to_owned(),
            until_ms,
        });
        Ok(Some(launch.clone()))
    }

    async fn swap(
        &self,
        expected: Phase,
        owner: &str,
        now_ms: i64,
        next: &Launch,
    ) -> Result<bool, StoreError> {
        let mut records = self.records();
        let Some((tenant, launch)) = records.get_mut(&next.id) else {
            return Ok(false);
        };
        let holds = launch
            .lease
            .as_ref()
            .is_some_and(|lease| lease.owner == owner && lease.until_ms >= now_ms);
        if *tenant != self.tenant || launch.phase != expected || !holds {
            return Ok(false);
        }
        let instance = next.instance.clone().or_else(|| launch.instance.clone());
        let lease = launch.lease.clone();
        *launch = Launch {
            instance,
            lease,
            ..next.clone()
        };
        Ok(true)
    }

    async fn release_lease(&self, id: Uuid, owner: &str) -> Result<(), StoreError> {
        let mut records = self.records();
        if let Some((tenant, launch)) = records.get_mut(&id) {
            match launch.lease.as_mut() {
                Some(lease) if *tenant == self.tenant && lease.owner == owner => {
                    lease.owner.clear();
                }
                _ => {}
            }
        }
        Ok(())
    }

    async fn slots(&self) -> Result<Vec<Slot>, StoreError> {
        let rows = self
            .makings
            .vm_slots(self.tenant)
            .await
            .map_err(db("read reservations"))?;
        let mine = self.mine();
        rows.into_iter()
            .map(|row| {
                let launch = mine.iter().find(|l| l.generation == row.generation);
                Ok(Slot {
                    ordinal: u16::try_from(row.ordinal).map_err(|_| StoreError {
                        what: "read reservations",
                    })?,
                    machine: row.machine,
                    generation: row.generation,
                    member: row.binding.map(|(agent, _)| agent),
                    launch: launch.map(|l| (l.id, l.state)),
                })
            })
            .collect()
    }

    async fn grants(&self) -> Result<Vec<u16>, StoreError> {
        let grants = self
            .makings
            .vm_grants(self.tenant)
            .await
            .map_err(db("read slot grants"))?;
        let mut grants: Vec<u16> = grants
            .into_iter()
            .filter_map(|g| u16::try_from(g).ok())
            .collect();
        grants.sort_unstable();
        Ok(grants)
    }

    async fn release_reservation(&self, generation: &str) -> Result<(), StoreError> {
        self.makings
            .release_vm(self.tenant, generation)
            .await
            .map_err(db("release a reservation"))
    }

    async fn stale(&self, before_ms: i64) -> Result<Vec<Launch>, StoreError> {
        let mid_way = |launch: &Launch| {
            matches!(
                launch.state,
                LaunchState::Running
                    | LaunchState::Pending
                    | LaunchState::ReadyServer
                    | LaunchState::CleanupPending
            ) && launch
                .lease
                .as_ref()
                .is_none_or(|lease| lease.until_ms < before_ms)
        };
        Ok(self.mine().into_iter().filter(mid_way).collect())
    }
}
