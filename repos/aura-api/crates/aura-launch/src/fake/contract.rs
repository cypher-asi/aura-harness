//! The store contract: what every [`LaunchStore`] must do, as cases run
//! against [`super::MemoryStore`] here and against aura-api's Postgres
//! store there, so the two cannot drift (`testing.md`, section 1).
//!
//! Each case panics with what differed. They need an empty tenant, and a
//! [`Seed`] to write legacy rows as an operator would.

// The cases assert by panicking, as tests do. They are compiled into the
// library (hidden) so aura-api's tests can run them on its own store, and
// nothing but tests calls them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::MemoryStore;
use crate::record::{numbered, Body, Cleanup, Launch, Lease, Secured};
use crate::store::{LaunchStore, Reserved};
use crate::wire::{LaunchState, NodeToken, Phase};
use async_trait::async_trait;
use std::sync::atomic::{AtomicU64, Ordering};
use uuid::Uuid;

/// What an operator, not the store, writes.
#[async_trait]
pub trait Seed: Send + Sync {
    /// A reservation with no launch: a machine made before launches.
    async fn add_legacy(&self, ordinal: u16, machine: &str, generation: &str, member: Option<&str>);
}

#[async_trait]
impl Seed for MemoryStore {
    async fn add_legacy(
        &self,
        ordinal: u16,
        machine: &str,
        generation: &str,
        member: Option<&str>,
    ) {
        MemoryStore::add_legacy(self, ordinal, machine, generation, member);
    }
}

/// A launch as `reserve` records it. `base` keeps machine names unique
/// across tenants sharing one database.
#[must_use]
pub fn sample(key: &str, member: char, ordinal: u16, base: &str) -> Launch {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let id =
        Uuid::from_u128(u128::from(NEXT.fetch_add(1, Ordering::SeqCst)) | (0x0192_u128 << 112));
    Launch {
        id,
        key: key.to_owned(),
        member: member.to_string().repeat(64),
        install: "desktop".into(),
        ordinal,
        machine: numbered(base, ordinal),
        generation: format!("{}{}", "0".repeat(32), id.simple()),
        node_token_hash: NodeToken::from_bytes([1; 32]).hash(),
        instance: None,
        phase: Phase::Create,
        state: LaunchState::Running,
        lease: None,
        body: Body {
            release: super::release(),
            user: "user-1".into(),
            owner: "0123abcd".into(),
            plan: None,
            created_ms: None,
            woke_ms: None,
            unanswered: 0,
            labels: std::collections::BTreeMap::new(),
            domain: None,
            plan_templates: Vec::new(),
            claimed: None,
            secured: Secured::default(),
            failure: None,
            cleanup: Cleanup::default(),
        },
    }
}

async fn created(store: &dyn LaunchStore, launch: &Launch) -> Launch {
    match store.reserve(launch).await.expect("reserve") {
        Reserved::Created(made) => made,
        other => panic!("expected a new launch, got {other:?}"),
    }
}

/// Run every case on `store`, an empty tenant.
pub async fn check_store(store: &dyn LaunchStore, seed: &dyn Seed, base: &str) {
    reservations(store, base).await;
    lease_and_swap(store, base).await;
    stale_and_slots(store, seed, base).await;
}

async fn reservations(store: &dyn LaunchStore, base: &str) {
    let first = created(store, &sample("key-1", 'a', 0, base)).await;
    assert_eq!(
        store.find("key-1", &"z".repeat(64)).await.unwrap(),
        Some(first.clone())
    );
    assert_eq!(
        store.find("key-9", &first.member).await.unwrap(),
        Some(first.clone())
    );
    let same_key = sample("key-1", 'b', 1, base);
    assert_eq!(
        store.reserve(&same_key).await.unwrap(),
        Reserved::Existing(first.clone())
    );
    let same_member = sample("key-2", 'a', 1, base);
    assert_eq!(
        store.reserve(&same_member).await.unwrap(),
        Reserved::Existing(first.clone())
    );
    let taken = sample("key-3", 'c', 0, base);
    assert_eq!(
        store.reserve(&taken).await.unwrap(),
        Reserved::SlotTaken,
        "slot 0 is taken"
    );
    // Any free ordinal needs no grant, past 63 too (migration 0013).
    created(store, &sample("key-3", 'c', 1, base)).await;
    created(store, &sample("key-4", 'e', 64, base)).await;
    assert_eq!(store.get(first.id).await.unwrap(), Some(first));
}

async fn lease_and_swap(store: &dyn LaunchStore, base: &str) {
    let row = created(store, &sample("key-l", 'd', 2, base)).await;
    let held = store
        .lease(row.id, "a", 1_000, 31_000)
        .await
        .unwrap()
        .expect("free");
    assert_eq!(
        held.lease,
        Some(Lease {
            owner: "a".into(),
            until_ms: 31_000
        })
    );
    assert_eq!(
        store.lease(row.id, "b", 2_000, 32_000).await.unwrap(),
        None,
        "held"
    );
    let mut next = held.clone();
    next.phase = Phase::Boot;
    next.instance = Some("instance-1".into());
    assert!(
        !store.swap(Phase::Create, "b", 2_000, &next).await.unwrap(),
        "not b's"
    );
    assert!(
        !store.swap(Phase::Node, "a", 2_000, &next).await.unwrap(),
        "not that phase"
    );
    assert!(store.swap(Phase::Create, "a", 2_000, &next).await.unwrap());
    assert!(
        !store.swap(Phase::Create, "a", 2_000, &next).await.unwrap(),
        "moved on"
    );
    expired_lease(store, row.id, &next).await;
}

/// A holder whose lease ran out writes nothing; the next request takes
/// over, and an instance once recorded stays.
async fn expired_lease(store: &dyn LaunchStore, id: Uuid, next: &Launch) {
    let mut later = next.clone();
    later.phase = Phase::Node;
    later.instance = None;
    assert!(
        !store.swap(Phase::Boot, "a", 40_000, &later).await.unwrap(),
        "lease ran out"
    );
    store
        .lease(id, "b", 40_000, 70_000)
        .await
        .unwrap()
        .expect("expired, so free");
    let mut replacement = later.clone();
    replacement.instance = Some("instance-2".into());
    assert!(
        !store
            .swap(Phase::Boot, "b", 41_000, &replacement)
            .await
            .unwrap(),
        "even the current lease owner cannot replace a recorded instance"
    );
    assert!(store.swap(Phase::Boot, "b", 41_000, &later).await.unwrap());
    let now = store.get(id).await.unwrap().unwrap();
    assert_eq!(
        now.instance.as_deref(),
        Some("instance-1"),
        "an instance is never cleared"
    );
    assert_eq!(now.phase, Phase::Node);
    store.release_lease(id, "b").await.unwrap();
    // A sweeper selected the old row before the last owner did work.
    assert!(
        store
            .lease_if_idle(id, "sweep", 80_000, 110_000, Some(70_000))
            .await
            .unwrap()
            .is_none(),
        "new activity invalidated the sweep"
    );
    store
        .lease(id, "c", 42_000, 72_000)
        .await
        .unwrap()
        .expect("given back, so free");
}

async fn stale_and_slots(store: &dyn LaunchStore, seed: &dyn Seed, base: &str) {
    let legacy_generation = "e".repeat(64);
    // A reservation above slot 0 always names its member (migration 0011).
    let legacy_member = "f".repeat(64);
    seed.add_legacy(
        5,
        &numbered(base, 5),
        &legacy_generation,
        Some(&legacy_member),
    )
    .await;
    let slots = store.slots().await.unwrap();
    let legacy = slots
        .iter()
        .find(|s| s.ordinal == 5)
        .expect("the legacy row");
    assert_eq!(legacy.launch, None, "a legacy row has no launch");
    let made = slots
        .iter()
        .find(|s| s.ordinal == 0)
        .expect("the first launch's row");
    assert_eq!(
        made.launch.map(|(_, state)| state),
        Some(LaunchState::Running)
    );
    let stale = store.stale(i64::MAX).await.unwrap();
    assert!(
        stale.iter().all(|l| l.state == LaunchState::Running),
        "{stale:?}"
    );
    assert!(!stale.is_empty());
    assert!(store
        .stale(0)
        .await
        .unwrap()
        .iter()
        .all(|l| l.lease.is_none()));
    store.release_reservation(&legacy_generation).await.unwrap();
    let left = store.slots().await.unwrap();
    assert!(left.iter().all(|s| s.ordinal != 5), "released");
    assert_eq!(left.len(), slots.len() - 1, "only that one");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_memory_store_keeps_the_contract() {
        let store = MemoryStore::default();
        check_store(&store, &store, super::super::BASE).await;
    }
}
