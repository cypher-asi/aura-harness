//! `POST /v1/github/protect`: the queue's ruleset, created with its
//! status pinned to the App and nobody bypassing, then updated; the one
//! manual step without Administration; admins only.

use super::{World, ALL, APP_ID};
use aura_hub_client::github::{QUEUE_STATUS_CONTEXT, RULESET_NAME};
use axum::http::StatusCode;
use serde_json::{json, Value};

async fn protect(world: &World, branch: &str) -> super::Answer {
    let ask = json!({ "repo": "acme/app", "branch": branch });
    world.post_json("/v1/github/protect", &ask).await
}

/// The ruleset GitHub must get, written out in full.
fn expected(branch: &str) -> Value {
    json!({
        "name": RULESET_NAME,
        "target": "branch",
        "enforcement": "active",
        "conditions": { "ref_name": { "include": [format!("refs/heads/{branch}")], "exclude": [] } },
        "bypass_actors": [],
        "rules": [
            { "type": "deletion" },
            { "type": "non_fast_forward" },
            { "type": "required_status_checks", "parameters": {
                "strict_required_status_checks_policy": false,
                "do_not_enforce_on_create": false,
                "required_status_checks": [{ "context": QUEUE_STATUS_CONTEXT, "integration_id": APP_ID }]
            } }
        ]
    })
}

#[tokio::test]
async fn an_admin_gets_the_ruleset_made_then_updated() {
    let world = World::new(true).await;
    world.linked(ALL, "admin").await;
    let made = protect(&world, "main").await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.text);
    let made = made.json();
    assert_eq!(made["created"], true);
    let id = made["ruleset_id"].as_u64().unwrap();
    assert_eq!(
        made["url"],
        format!("https://github.com/acme/app/rules/{id}")
    );
    {
        let state = world.fake.state();
        assert_eq!(state.rulesets.len(), 1);
        assert_eq!(state.rulesets[0].body, expected("main"));
        assert!(state.tokens.is_empty(), "every token revoked");
        assert_eq!(state.revoked.len(), 2);
        let admin = &state.mints.last().unwrap().permissions;
        assert_eq!(admin.len(), 1);
        assert_eq!(admin["administration"], "write");
    }

    let again = protect(&world, "release/1").await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text);
    assert_eq!(again.json()["created"], false);
    assert_eq!(again.json()["ruleset_id"], id);
    let state = world.fake.state();
    assert_eq!(state.rulesets.len(), 1, "updated, not another");
    assert_eq!(state.rulesets[0].body, expected("release/1"));
    assert!(state.tokens.is_empty());
}

#[tokio::test]
async fn without_administration_it_answers_the_one_manual_step() {
    let world = World::new(true).await;
    let granted = [
        ("contents", "write"),
        ("pull_requests", "write"),
        ("statuses", "write"),
    ];
    world.linked(&granted, "admin").await;
    let answer = protect(&world, "main").await;
    assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.text);
    let error = &answer.json()["error"];
    assert_eq!(error["code"], "GITHUB_MANUAL_STEP");
    assert_eq!(error["url"], "https://github.com/acme/app/settings/rules");
    let message = error["message"].as_str().unwrap();
    for part in [
        "Administration and Commit statuses permissions on acme",
        "ruleset for main at https://github.com/acme/app/settings/rules",
        "require status check aura/merge-queue from the Aura app",
        "block force pushes",
        "restrict deletions",
    ] {
        assert!(message.contains(part), "{message}");
    }
    let state = world.fake.state();
    assert!(state.rulesets.is_empty());
    assert!(state.tokens.is_empty());
}

#[tokio::test]
async fn without_statuses_it_is_the_manual_step_too() {
    let world = World::new(true).await;
    let granted = [("contents", "write"), ("administration", "write")];
    world.linked(&granted, "admin").await;
    let answer = protect(&world, "main").await;
    assert_eq!(answer.code(), "GITHUB_MANUAL_STEP");
}

#[tokio::test]
async fn only_an_admin_protects() {
    let world = World::new(true).await;
    world.linked(ALL, "maintain").await;
    let answer = protect(&world, "main").await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.text);
    assert_eq!(answer.code(), "GITHUB_NO_ACCESS");
    let state = world.fake.state();
    assert!(state.rulesets.is_empty());
    assert_eq!(state.revoked.len(), 1, "the reader token is revoked");
    assert!(state.tokens.is_empty());
}

#[tokio::test]
async fn a_bad_branch_or_no_link_is_refused() {
    let world = World::new(true).await;
    let answer = protect(&world, "main").await;
    assert_eq!(answer.code(), "GITHUB_NOT_CONNECTED");
    world.linked(ALL, "admin").await;
    for branch in ["", "a..b", "-x", "a b"] {
        let answer = protect(&world, branch).await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{branch}");
        assert_eq!(answer.code(), "INVALID_GITHUB_ASK");
    }
    assert!(world.fake.state().mints.is_empty());
}
