//! What a failed attempt leaves: nothing. A broken fence, failed checks,
//! a failed install or an attempt past its deadline destroy the machine
//! and the hub's keys and retire its row; a transient boxd error is
//! retried; a user can start only so many hubs a day.

use super::World;
use crate::support::USER;
use aura_api::cloud_hubs::{Boxd, BoxdError, NewHubVm, STARTS_PER_DAY};
use axum::http::StatusCode;
use std::collections::BTreeMap;

/// Nothing of the hub is left in boxd or aura-api.
async fn nothing_left(world: &World) {
    assert!(world.machines().is_empty(), "{:?}", world.machines());
    assert_eq!(world.key_count(), 0);
    let (status, row) = world.send(USER, "GET", "/v1/hub").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{row}");
}

#[tokio::test]
async fn a_key_that_reaches_the_hub_is_never_handed_over_and_the_attempt_is_undone() {
    let world = World::new().await;
    world.boxd.state().fence_broken = true;
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "failed", "{hub}");
    assert!(hub["reason"]
        .as_str()
        .unwrap()
        .contains("reaches its machine"));
    let handed = world
        .boxd
        .state()
        .stdins
        .iter()
        .any(|(c, _)| c.ends_with("key-file"));
    assert!(!handed, "a key that reaches the hub was handed over");
    nothing_left(&world).await;
}

#[tokio::test]
async fn failed_checks_undo_the_attempt() {
    let world = World::new().await;
    world.boxd.state().checks_fail = Some("The hub runs as user `root`.".to_string());
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "failed");
    assert!(hub["reason"].as_str().unwrap().contains("root"));
    assert_eq!(world.count("CreateApiKey"), 0);
    nothing_left(&world).await;
}

#[tokio::test]
async fn a_failed_install_undoes_the_attempt() {
    let world = World::new().await;
    world.boxd.state().setup_exit = 3;
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "failed");
    assert!(hub["reason"].as_str().unwrap().contains("exited with 3"));
    nothing_left(&world).await;
}

#[tokio::test]
async fn an_attempt_past_its_deadline_is_undone() {
    let world = World::new().await;
    world.boxd.state().setup_polls = 1000;
    let (_, first) = world.post(USER).await;
    assert_eq!(first["cloud_hub"]["state"], "making");
    assert_eq!(world.machines().len(), 1);
    world.later(21 * 60 * 1000);
    let (_, late) = world.post(USER).await;
    assert_eq!(late["cloud_hub"]["state"], "failed", "{late}");
    assert!(late["cloud_hub"]["reason"]
        .as_str()
        .unwrap()
        .contains("20 minutes"));
    nothing_left(&world).await;
}

#[tokio::test]
async fn a_transient_boxd_error_is_retried_on_the_next_poll() {
    let world = World::new().await;
    world.boxd.fail_next(
        "CreateVm",
        BoxdError::Unavailable {
            op: "CreateVm",
            why: "timed out".to_string(),
        },
    );
    let (_, first) = world.post(USER).await;
    assert_eq!(first["cloud_hub"]["state"], "making");
    assert!(first["cloud_hub"]["reason"]
        .as_str()
        .unwrap()
        .contains("timed out"));
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "ready", "{hub}");
}

#[tokio::test]
async fn a_machine_of_the_hubs_name_that_isnt_labelled_as_the_users_hub_is_not_taken() {
    let world = World::new().await;
    // A first attempt names the machine; then someone else's machine
    // takes the name.
    world.boxd.state().setup_polls = 1000;
    let (_, first) = world.post(USER).await;
    let machine = first["cloud_hub"]["machine"].as_str().unwrap().to_string();
    let (status, _) = world.send(USER, "DELETE", "/v1/hub/cloud").await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let squatter = NewHubVm {
        name: machine.clone(),
        size: "2x8".to_string(),
        labels: BTreeMap::new(),
    };
    world.boxd.create(&squatter).await.unwrap();
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "failed");
    assert!(hub["reason"].as_str().unwrap().contains("isn't labelled"));
}

#[tokio::test]
async fn a_user_can_start_only_so_many_hubs_a_day() {
    let world = World::new().await;
    world.boxd.state().setup_exit = 1;
    for _ in 0..STARTS_PER_DAY {
        let hub = world.make(USER, 5).await;
        assert_eq!(hub["state"], "failed");
    }
    let (status, body) = world.post(USER).await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert_eq!(body["error"]["code"], "TOO_MANY_HUBS");
    world.later(25 * 60 * 60 * 1000);
    let (status, _) = world.post(USER).await;
    assert_eq!(status, StatusCode::OK);
}
