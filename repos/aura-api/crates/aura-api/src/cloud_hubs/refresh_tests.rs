//! Refreshing a made hub: a key rotation or a new build, never a new
//! attempt and never a destroy; and a build that isn't published makes
//! nothing.

use super::fake::FakeBoxd;
use super::making::{MakeState, KEY_REFRESH_AFTER_MS};
use super::tests::Rows;
use super::{Clock, CloudHubs, MakeError, Makings, MemoryMakings};
use crate::config::HubBuild;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::time::Duration;

const NOW: i64 = 1_800_000_000_000;
const DAY_MS: i64 = 24 * 60 * 60 * 1000;

struct World {
    boxd: FakeBoxd,
    makings: Arc<MemoryMakings>,
    rows: Rows,
    now: Arc<AtomicI64>,
}

impl World {
    fn new() -> Self {
        Self {
            boxd: FakeBoxd::new(),
            makings: Arc::new(MemoryMakings::default()),
            rows: Rows::new(),
            now: Arc::new(AtomicI64::new(NOW)),
        }
    }

    fn hubs(&self, build: HubBuild) -> CloudHubs {
        let now = Arc::clone(&self.now);
        let clock: Clock = Arc::new(move || now.load(Ordering::SeqCst));
        CloudHubs {
            boxd: Arc::new(self.boxd.clone()),
            makings: Arc::clone(&self.makings) as Arc<dyn Makings>,
            build,
            api_origin: "https://api.aura.test".to_string(),
            clock,
            budget: Duration::from_secs(5),
        }
    }

    fn later(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }

    fn count(&self, op: &str) -> usize {
        self.boxd
            .calls()
            .iter()
            .filter(|call| call.starts_with(op))
            .count()
    }

    fn key_ids(&self) -> Vec<String> {
        self.boxd.state().keys.keys().cloned().collect()
    }

    /// Make the hub with `build` until it is ready.
    async fn made(&self, build: &HubBuild) {
        let made = self.hubs(build.clone()).make(&self.rows.owner()).await;
        assert_eq!(made.unwrap().state, MakeState::Ready);
    }
}

fn build(sha: char) -> HubBuild {
    HubBuild {
        url: "https://builds.aura.test/aura".to_string(),
        sha256: Some(sha.to_string().repeat(64)),
    }
}

#[tokio::test]
async fn a_hub_whose_key_and_build_are_current_is_left_alone() {
    let world = World::new();
    world.made(&build('a')).await;
    let before = world.boxd.calls().len();
    world.later(DAY_MS);
    world.made(&build('a')).await;
    assert_eq!(world.boxd.calls().len(), before, "{:?}", world.boxd.calls());
}

#[tokio::test]
async fn an_old_key_is_rotated_on_the_running_hub_and_the_old_one_deleted() {
    let world = World::new();
    world.made(&build('a')).await;
    let first = world.key_ids();
    world.later(KEY_REFRESH_AFTER_MS + DAY_MS);
    world.made(&build('a')).await;
    let second = world.key_ids();
    assert_eq!(second.len(), 1, "{second:?}");
    assert_ne!(first, second, "a new key");
    assert_eq!(world.count("CreateVm"), 1, "no new machine");
    assert_eq!(world.count("DestroyVm"), 0);
    let kept = world.makings.get(world.rows.tenant).await.unwrap().unwrap();
    assert!(!kept.refreshing);
    assert_eq!(kept.starts_ms.len(), 1, "a refresh isn't an attempt");
}

#[tokio::test]
async fn a_new_build_is_installed_on_the_running_hub() {
    let world = World::new();
    world.made(&build('a')).await;
    world.made(&build('b')).await;
    let kept = world.makings.get(world.rows.tenant).await.unwrap().unwrap();
    assert_eq!(kept.sha256, Some("b".repeat(64)));
    let installed_b = world
        .boxd
        .calls()
        .iter()
        .any(|call| call.contains(&"b".repeat(64)));
    assert!(installed_b, "{:?}", world.boxd.calls());
    assert_eq!(world.count("DestroyVm"), 0);
}

#[tokio::test]
async fn a_refresh_that_fails_leaves_the_hub_running_with_its_key() {
    let world = World::new();
    world.made(&build('a')).await;
    let first = world.key_ids();
    world.boxd.state().fence_broken = true;
    world.later(KEY_REFRESH_AFTER_MS + DAY_MS);
    let after = world
        .hubs(build('a'))
        .make(&world.rows.owner())
        .await
        .unwrap();
    assert_eq!(after.state, MakeState::Ready);
    assert!(after.reason.unwrap().contains("runs as before"));
    assert_eq!(world.key_ids(), first, "the key before is kept");
    assert_eq!(world.count("DestroyVm"), 0);
    assert_eq!(world.boxd.state().machines.len(), 1);
}

#[tokio::test]
async fn without_a_published_build_nothing_is_made_or_counted() {
    let world = World::new();
    let missing = HubBuild {
        // Nothing listens on port 1, so the sha256 can't be read.
        url: "https://127.0.0.1:1/aura".to_string(),
        sha256: None,
    };
    let made = world.hubs(missing).make(&world.rows.owner()).await;
    assert!(matches!(made, Err(MakeError::NoBuild(_))), "{made:?}");
    assert!(world.boxd.calls().is_empty(), "{:?}", world.boxd.calls());
    let kept = world.makings.get(world.rows.tenant).await.unwrap();
    assert!(kept.is_none(), "no attempt is recorded");
}
