//! Putting a made hub to sleep and waking it with the next make.

use super::boxd::VmStatus;
use super::making::{MakeState, Step, KEY_REFRESH_AFTER_MS};
use super::refresh_tests::World;
use super::tests::build;
use super::Makings;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

fn machine_status(world: &World) -> VmStatus {
    let state = world.boxd.state();
    let hub = state
        .machines
        .values()
        .find(|vm| vm.name.starts_with("aura-hub-"))
        .expect("the hub's machine");
    hub.status.clone()
}

#[tokio::test]
async fn sleep_hibernates_the_made_hub_and_keeps_everything() {
    let world = World::new();
    world.made(&build('a')).await;
    let keys = world.boxd.state().keys.len();
    let slept = world.hubs().sleep(&world.rows.owner()).await.unwrap();
    let slept = slept.expect("a hub");
    assert!(slept.asleep);
    assert_eq!(slept.state, MakeState::Ready);
    assert_eq!(machine_status(&world), VmStatus::Stopped);
    assert_eq!(world.boxd.state().keys.len(), keys);
    assert_eq!(world.count("DestroyVm"), 0);
    let again = world.hubs().sleep(&world.rows.owner()).await.unwrap();
    assert!(again.expect("a hub").asleep);
    assert_eq!(world.count("HibernateVm"), 1, "asleep already");
}

#[tokio::test]
async fn sleep_without_a_hub_says_none_and_a_hub_being_made_isnt_slept() {
    let world = World::new();
    assert!(world
        .hubs()
        .sleep(&world.rows.owner())
        .await
        .unwrap()
        .is_none());
    world.boxd.state().setup_polls = 1000;
    let making = world
        .hubs()
        .make(&world.rows.owner(), &build('a'))
        .await
        .unwrap();
    assert_eq!(making.state, MakeState::Making);
    let left = world.hubs().sleep(&world.rows.owner()).await.unwrap();
    assert!(!left.expect("an attempt").asleep);
    assert_eq!(world.count("HibernateVm"), 0);
}

#[tokio::test]
async fn the_next_make_wakes_an_asleep_hub_without_reinstalling_or_a_new_key() {
    let world = World::new();
    world.made(&build('a')).await;
    world.hubs().sleep(&world.rows.owner()).await.unwrap();
    let keys_before: Vec<String> = world.boxd.state().keys.keys().cloned().collect();
    let jobs_before = world.count("Exec");
    world.later(DAY_MS);
    world.made(&build('a')).await;
    assert_eq!(machine_status(&world), VmStatus::Running);
    let kept = world.makings.get(world.rows.tenant).await.unwrap().unwrap();
    assert!(!kept.asleep && !kept.refreshing);
    assert_eq!(kept.step, Step::Done);
    let keys_after: Vec<String> = world.boxd.state().keys.keys().cloned().collect();
    assert_eq!(keys_before, keys_after, "a wake rotates no key");
    assert_eq!(
        world.count("Exec"),
        jobs_before,
        "a wake runs nothing on the hub"
    );
}

#[tokio::test]
async fn waking_on_a_new_build_installs_it_and_an_old_key_is_rotated() {
    let world = World::new();
    world.made(&build('a')).await;
    world.hubs().sleep(&world.rows.owner()).await.unwrap();
    world.later(KEY_REFRESH_AFTER_MS + DAY_MS);
    world.made(&build('b')).await;
    let kept = world.makings.get(world.rows.tenant).await.unwrap().unwrap();
    assert!(!kept.asleep);
    assert_eq!(kept.sha256, Some("b".repeat(64)));
    assert_eq!(world.count("CreateApiKey"), 2, "the key was rotated too");
    assert_eq!(machine_status(&world), VmStatus::Running);
}
