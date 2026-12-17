//! [`MemoryStore`]: one tenant's launch record in memory, with the rules
//! migration 0012 and aura-db enforce: one launch per idempotency key, one
//! open launch per member, one reservation per ordinal and per member, an
//! ordinal above 0 only with a grant, and the phase-and-lease swap.

use crate::record::{Launch, Lease};
use crate::store::{LaunchStore, Reserved, Slot, StoreError};
use crate::wire::{LaunchState, Phase};
use async_trait::async_trait;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use uuid::Uuid;

/// A reservation row, as `account_vms` holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub ordinal: u16,
    pub machine: String,
    pub generation: String,
    pub member: Option<String>,
}

/// The store's contents.
#[derive(Debug, Default)]
pub struct Contents {
    pub launches: BTreeMap<Uuid, Launch>,
    pub rows: Vec<Row>,
    pub grants: Vec<u16>,
    /// Calls to fail next, by store method name, with how many times.
    pub failing: Vec<(&'static str, u32)>,
    /// A reservation another request commits just before the next
    /// `reserve`: a lost race.
    pub racing: Option<Row>,
}

/// One tenant's store in memory. Clones share state.
#[derive(Debug, Clone, Default)]
pub struct MemoryStore(Arc<Mutex<Contents>>);

const OPEN: fn(&Launch) -> bool = |launch| !launch.state.is_terminal();

impl MemoryStore {
    pub fn contents(&self) -> MutexGuard<'_, Contents> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Grant the extra ordinal `ordinal`.
    pub fn grant(&self, ordinal: u16) {
        self.contents().grants.push(ordinal);
    }

    /// A reservation with no launch: a machine made before launch records.
    pub fn add_legacy(&self, ordinal: u16, machine: &str, generation: &str, member: Option<&str>) {
        self.contents().rows.push(Row {
            ordinal,
            machine: machine.to_owned(),
            generation: generation.to_owned(),
            member: member.map(str::to_owned),
        });
    }

    /// Fail the next `times` calls of the method `what`.
    pub fn fail(&self, what: &'static str, times: u32) {
        self.contents().failing.push((what, times));
    }

    fn check(&self, what: &'static str) -> Result<MutexGuard<'_, Contents>, StoreError> {
        let mut contents = self.contents();
        if let Some(at) = contents
            .failing
            .iter()
            .position(|(name, n)| *name == what && *n > 0)
        {
            contents.failing[at].1 -= 1;
            return Err(StoreError { what });
        }
        Ok(contents)
    }
}

fn find(contents: &Contents, key: &str, member: &str) -> Option<Launch> {
    let by_key = contents.launches.values().find(|l| l.key == key);
    by_key
        .or_else(|| {
            contents
                .launches
                .values()
                .find(|l| l.member == member && OPEN(l))
        })
        .cloned()
}

fn row_free(contents: &Contents, launch: &Launch) -> bool {
    let granted = launch.ordinal == 0 || contents.grants.contains(&launch.ordinal);
    let taken = contents.rows.iter().any(|row| {
        row.ordinal == launch.ordinal
            || row.machine == launch.machine
            || row.generation == launch.generation
            || row.member.as_deref() == Some(launch.member.as_str())
    });
    granted && !taken
}

#[async_trait]
impl LaunchStore for MemoryStore {
    async fn find(&self, key: &str, member: &str) -> Result<Option<Launch>, StoreError> {
        let contents = self.check("find")?;
        Ok(find(&contents, key, member))
    }

    async fn reserve(&self, launch: &Launch) -> Result<Reserved, StoreError> {
        let mut contents = self.check("reserve")?;
        if let Some(row) = contents.racing.take() {
            contents.rows.push(row);
        }
        if let Some(found) = find(&contents, &launch.key, &launch.member) {
            return Ok(Reserved::Existing(found));
        }
        if !row_free(&contents, launch) {
            return Ok(Reserved::SlotTaken);
        }
        contents.rows.push(Row {
            ordinal: launch.ordinal,
            machine: launch.machine.clone(),
            generation: launch.generation.clone(),
            member: Some(launch.member.clone()),
        });
        contents.launches.insert(launch.id, launch.clone());
        Ok(Reserved::Created(launch.clone()))
    }

    async fn get(&self, id: Uuid) -> Result<Option<Launch>, StoreError> {
        Ok(self.check("get")?.launches.get(&id).cloned())
    }

    async fn lease(
        &self,
        id: Uuid,
        owner: &str,
        now_ms: i64,
        until_ms: i64,
    ) -> Result<Option<Launch>, StoreError> {
        let mut contents = self.check("lease")?;
        let Some(launch) = contents.launches.get_mut(&id) else {
            return Ok(None);
        };
        let free = launch.lease.as_ref().is_none_or(|lease| {
            lease.owner.is_empty() || lease.owner == owner || lease.until_ms < now_ms
        });
        if launch.state.is_terminal() || !free {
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
        let mut contents = self.check("swap")?;
        let Some(launch) = contents.launches.get_mut(&next.id) else {
            return Ok(false);
        };
        let holds = launch
            .lease
            .as_ref()
            .is_some_and(|lease| lease.owner == owner && lease.until_ms >= now_ms);
        if launch.phase != expected || !holds {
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
        let mut contents = self.check("release_lease")?;
        // Postgres keeps `lease_until_ms`: it dates the launch's last
        // activity for the sweeper.
        if let Some(lease) = contents
            .launches
            .get_mut(&id)
            .and_then(|l| l.lease.as_mut())
        {
            if lease.owner == owner {
                lease.owner.clear();
            }
        }
        Ok(())
    }

    async fn slots(&self) -> Result<Vec<Slot>, StoreError> {
        let contents = self.check("slots")?;
        let launch_of = |generation: &str| {
            contents
                .launches
                .values()
                .find(|l| l.generation == generation)
                .map(|l| (l.id, l.state))
        };
        let mut slots: Vec<Slot> = contents
            .rows
            .iter()
            .map(|row| Slot {
                ordinal: row.ordinal,
                machine: row.machine.clone(),
                generation: row.generation.clone(),
                member: row.member.clone(),
                launch: launch_of(&row.generation),
            })
            .collect();
        slots.sort_by_key(|slot| slot.ordinal);
        Ok(slots)
    }

    async fn grants(&self) -> Result<Vec<u16>, StoreError> {
        let mut grants = self.check("grants")?.grants.clone();
        grants.sort_unstable();
        Ok(grants)
    }

    async fn release_reservation(&self, generation: &str) -> Result<(), StoreError> {
        self.check("release_reservation")?
            .rows
            .retain(|row| row.generation != generation);
        Ok(())
    }

    async fn stale(&self, before_ms: i64) -> Result<Vec<Launch>, StoreError> {
        let contents = self.check("stale")?;
        let mid_way = |launch: &&Launch| {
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
        Ok(contents
            .launches
            .values()
            .filter(mid_way)
            .cloned()
            .collect())
    }
}
