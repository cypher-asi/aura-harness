//! `POST /v1/hub/cloud/sleep`: the made hub is hibernated when its user
//! brings their last coordinator home, and the next make wakes it.

use super::World;
use crate::support::{call, token_for, USER};
use axum::http::StatusCode;

#[tokio::test]
async fn sleep_hibernates_the_hub_and_the_next_make_wakes_it() {
    let world = World::new().await;
    let hub = world.make(USER, 5).await;
    assert_eq!(hub["state"], "ready", "{hub}");
    let (status, slept) = world.send(USER, "POST", "/v1/hub/cloud/sleep").await;
    assert_eq!(status, StatusCode::OK, "{slept}");
    assert_eq!(slept["cloud_hub"]["asleep"], true);
    assert_eq!(world.count("HibernateVm"), 1);
    let woken = world.make(USER, 5).await;
    assert_eq!(woken["state"], "ready", "{woken}");
    assert_eq!(woken["asleep"], false);
    assert_eq!(woken["machine"], hub["machine"]);
    assert_eq!(world.count("CreateVm"), 1, "woken, not made again");
}

#[tokio::test]
async fn sleep_needs_a_fresh_sign_in_and_a_hub() {
    let world = World::new().await;
    let stale = token_for(USER, "session-1", 3600);
    let (status, _, body) = call(&world.app, "POST", "/v1/hub/cloud/sleep", Some(&stale)).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
    let (status, body) = world.send(USER, "POST", "/v1/hub/cloud/sleep").await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert!(world.boxd.calls().is_empty());
}
