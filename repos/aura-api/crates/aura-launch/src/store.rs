//! [`LaunchStore`]: the launch record and the reservations beside it, for
//! one tenant. aura-api implements it over aura-db (`vm_launches`,
//! `account_vms`); `crate::fake::MemoryStore` in tests, with the same
//! rules. Any free ordinal may be reserved: a user has no fixed number of
//! slots.

use crate::record::Launch;
use crate::wire::{LaunchState, Phase};
use async_trait::async_trait;
use uuid::Uuid;

/// The store failed; the launch is as it was. Holds no database text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the launch store could not {what}")]
pub struct StoreError {
    pub what: &'static str,
}

/// One `account_vms` reservation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slot {
    pub ordinal: u16,
    pub machine: String,
    pub generation: String,
    /// The agent it is for; `None` on a legacy primary.
    pub member: Option<String>,
    /// The launch of its generation and how it stands; `None` for a
    /// legacy row, which launch never claims, enrolls or sweeps.
    pub launch: Option<(Uuid, LaunchState)>,
}

/// What [`LaunchStore::reserve`] did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reserved {
    /// The launch and its reservation were written together.
    Created(Launch),
    /// Its key or member already has this launch; nothing was written.
    Existing(Launch),
    /// The ordinal, or the member, was taken meanwhile; nothing written.
    SlotTaken,
}

/// The launch record of one tenant. Every write but `reserve` is a
/// compare-and-swap on phase and lease.
#[async_trait]
pub trait LaunchStore: Send + Sync {
    /// The launch `key` made, else `member`'s open launch.
    async fn find(&self, key: &str, member: &str) -> Result<Option<Launch>, StoreError>;
    /// Write `launch` with its `account_vms` row, in one transaction.
    async fn reserve(&self, launch: &Launch) -> Result<Reserved, StoreError>;
    async fn get(&self, id: Uuid) -> Result<Option<Launch>, StoreError>;
    /// Take the lease for `owner` until `until_ms` when free, `owner`'s or
    /// expired at `now_ms`; `None` when another holds it or it is closed.
    async fn lease(
        &self,
        id: Uuid,
        owner: &str,
        now_ms: i64,
        until_ms: i64,
    ) -> Result<Option<Launch>, StoreError> {
        self.lease_if_idle(id, owner, now_ms, until_ms, None).await
    }
    /// As [`Self::lease`], but atomically recheck last activity when sweeping.
    async fn lease_if_idle(
        &self,
        id: Uuid,
        owner: &str,
        now_ms: i64,
        until_ms: i64,
        before_ms: Option<i64>,
    ) -> Result<Option<Launch>, StoreError>;
    /// Replace the launch with `next` if it is still in `expected` and
    /// `owner`'s lease holds at `now_ms`. Keeps the recorded instance when
    /// `next` has none and refuses a different instance once recorded.
    async fn swap(
        &self,
        expected: Phase,
        owner: &str,
        now_ms: i64,
        next: &Launch,
    ) -> Result<bool, StoreError>;
    async fn release_lease(&self, id: Uuid, owner: &str) -> Result<(), StoreError>;
    /// Every reservation of the tenant, launch-made and legacy.
    async fn slots(&self) -> Result<Vec<Slot>, StoreError>;
    /// Drop the reservation of `generation`, and only it.
    async fn release_reservation(&self, generation: &str) -> Result<(), StoreError>;
    /// Launches mid-way whose lease ended before `before_ms`.
    async fn stale(&self, before_ms: i64) -> Result<Vec<Launch>, StoreError>;
}
