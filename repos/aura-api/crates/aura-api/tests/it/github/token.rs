//! `POST /v1/github/token`: the right permissions per kind, dropped when
//! not granted, refused without a link, an installation or push access.

use super::{World, ALL};
use axum::http::{header, StatusCode};
use serde_json::{json, Value};

async fn token(world: &World, repo: &str, access: &str) -> super::Answer {
    let ask = json!({ "repo": repo, "access": access });
    world.post_json("/v1/github/token", &ask).await
}

/// The permissions of the last mint asked for.
fn last_mint(world: &World) -> Vec<(String, String)> {
    let state = world.fake.state();
    state
        .mints
        .last()
        .unwrap()
        .permissions
        .clone()
        .into_iter()
        .collect()
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter()
        .map(|(n, l)| ((*n).to_string(), (*l).to_string()))
        .collect()
}

#[tokio::test]
async fn each_kind_of_token_asks_for_its_permissions() {
    let world = World::new(true).await;
    world.linked(ALL, "write").await;

    let member = token(&world, "acme/app", "member").await;
    assert_eq!(member.status, StatusCode::OK, "{}", member.text);
    assert_eq!(member.headers[header::CACHE_CONTROL], "no-store");
    let body = member.json();
    assert!(body["token"].as_str().unwrap().starts_with("ghs_fake_"));
    assert_eq!(body["repository_id"], 11);
    assert_eq!(body["full_name"], "acme/app");
    assert_eq!(
        (body["workflows"].clone(), body["statuses"].clone()),
        (json!(false), json!(false))
    );
    assert_eq!(
        last_mint(&world),
        pairs(&[("contents", "write"), ("pull_requests", "write")])
    );

    let land = token(&world, "acme/app", "land").await.json();
    assert_eq!(
        (land["workflows"].clone(), land["statuses"].clone()),
        (json!(true), json!(true))
    );
    assert_eq!(
        last_mint(&world),
        pairs(&[
            ("contents", "write"),
            ("pull_requests", "write"),
            ("statuses", "write"),
            ("workflows", "write")
        ])
    );

    let read = token(&world, "ACME/app", "read").await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.text);
    assert_eq!(last_mint(&world), pairs(&[("contents", "read")]));
    assert!(
        world.fake.state().revoked.is_empty(),
        "handed over, not revoked"
    );
}

#[tokio::test]
async fn a_land_token_drops_statuses_the_installation_lacks() {
    let world = World::new(true).await;
    let granted = [
        ("contents", "write"),
        ("pull_requests", "write"),
        ("workflows", "write"),
    ];
    world.linked(&granted, "maintain").await;
    let land = token(&world, "acme/app", "land").await;
    assert_eq!(land.status, StatusCode::OK, "{}", land.text);
    assert_eq!(land.json()["workflows"], true);
    assert_eq!(land.json()["statuses"], false);
    assert_eq!(world.fake.state().mints.len(), 2);
    assert_eq!(
        last_mint(&world),
        pairs(&[
            ("contents", "write"),
            ("pull_requests", "write"),
            ("workflows", "write")
        ])
    );
}

#[tokio::test]
async fn without_a_link_it_is_not_connected() {
    let world = World::new(true).await;
    world.github_user(ALL, "write");
    let answer = token(&world, "acme/app", "member").await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(answer.code(), "GITHUB_NOT_CONNECTED");
    world.send("POST", "/v1/sign-in", true, None).await;
    let answer = token(&world, "acme/app", "member").await;
    assert_eq!(answer.code(), "GITHUB_NOT_CONNECTED");
    assert!(world.fake.state().mints.is_empty());
}

#[tokio::test]
async fn without_the_app_on_the_repo_it_says_where_to_install() {
    let world = World::new(true).await;
    world.linked(ALL, "write").await;
    let answer = token(&world, "acme/other", "member").await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.text);
    let error = &answer.json()["error"];
    assert_eq!(error["code"], "GITHUB_NOT_INSTALLED");
    assert_eq!(
        error["install_url"],
        "https://github.com/apps/aura-test/installations/new"
    );
    assert!(error["message"].as_str().unwrap().contains("acme/other"));
}

#[tokio::test]
async fn without_push_the_token_is_revoked_and_refused() {
    let world = World::new(true).await;
    world.linked(ALL, "write").await;
    world.fake.set_role("acme/app", "octo", 7, "read");
    let answer = token(&world, "acme/app", "member").await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.text);
    assert_eq!(answer.code(), "GITHUB_NO_ACCESS");
    assert!(!answer.text.contains("ghs_"), "{}", answer.text);
    {
        let state = world.fake.state();
        assert_eq!(state.revoked.len(), 1);
        assert!(state.tokens.is_empty(), "nothing live left");
    }

    let read = token(&world, "acme/app", "read").await;
    assert_eq!(read.status, StatusCode::OK, "read needs only read");
    world.fake.set_role("acme/app", "octo", 7, "none");
    let read = token(&world, "acme/app", "read").await;
    assert_eq!(read.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_malformed_ask_is_400() {
    let world = World::new(true).await;
    world.linked(ALL, "write").await;
    for ask in [
        json!({ "repo": "acme", "access": "member" }),
        json!({ "repo": "acme/app/x", "access": "member" }),
        json!({ "repo": "acme/app", "access": "admin" }),
        Value::Null,
    ] {
        let answer = world.post_json("/v1/github/token", &ask).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{ask}");
        assert_eq!(answer.code(), "INVALID_GITHUB_ASK", "{ask}");
    }
}
