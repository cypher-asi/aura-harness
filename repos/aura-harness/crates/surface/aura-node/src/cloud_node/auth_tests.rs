//! Which routes a claim's token opens, and for how long.

use super::super::tests::{bearer, claim, node};
use super::Caller;
use aura_core_protocol::cloud::{NodeClaim, NodeRole};
use axum::http::StatusCode;
use std::time::{Duration, Instant};

const SEED: &str = "/v1/workspace/seed";

fn managed_claim() -> NodeClaim {
    let mut grant = claim(Vec::new());
    grant.node_id = "aura-vm-0123abcd4567ef890123456789abcdef".into();
    grant.owner = Some("0123abcd".into());
    grant.role = Some(NodeRole::Agent);
    grant.expires_in_secs = Some(60);
    grant
}

#[test]
fn seed_needs_a_live_agent_token_for_managed_and_legacy_nodes() {
    let node = node();
    let token = bearer("node-token-0123456789");
    let mut legacy = managed_claim();
    legacy.node_id = "aura-agent-install-member".into();
    legacy.owner = None;
    for mut grant in [managed_claim(), legacy] {
        node.apply_claim(grant.clone(), 8080);
        let now = Instant::now();
        assert_eq!(node.authorize_at(&token, SEED, now), Ok(Caller::Hub));
        assert_eq!(
            node.authorize_at(&bearer("wrong-token-0123456789"), SEED, now),
            Err(StatusCode::UNAUTHORIZED)
        );
        assert_eq!(
            node.authorize_at(&token, SEED, now + Duration::from_secs(60)),
            Err(StatusCode::UNAUTHORIZED)
        );
        for role in [None, Some(NodeRole::Runner), Some(NodeRole::Provider)] {
            grant.role = role;
            node.apply_claim(grant.clone(), 8080);
            assert_eq!(node.authorize(&token, SEED), Err(StatusCode::FORBIDDEN));
        }
        grant.role = Some(NodeRole::Agent);
        grant.expires_in_secs = None;
        node.apply_claim(grant, 8080);
        assert_eq!(node.authorize(&token, SEED), Err(StatusCode::FORBIDDEN));
    }
}

#[test]
fn managed_seed_requires_a_canonical_vm_id() {
    let node = node();
    let token = bearer("node-token-0123456789");
    for id in [
        "aura-re36-3f9c",
        "aura-vm-0123abcd4567ef890123456789abcde",
        "aura-vm-0123abcd4567ef890123456789abcdef0",
        "aura-vm-0123abcd4567ef890123456789abcdeF",
        "aura-vm-0123abcd4567ef890123456789abcdeg",
        "aura-vm-0123abcd4567ef890123456789abcdef-0",
        "aura-vm-0123abcd4567ef890123456789abcdef-01",
        "aura-vm-0123abcd4567ef890123456789abcdef-32768",
        "aura-vm-0123abcd4567ef890123456789abcdef-",
        "aura-vm-0123abcd4567ef890123456789abcdef--1",
        "aura-vm-0123abcd4567ef890123456789abcdef-1-2",
        "aura-vm-0123abcd4567ef890123456789abcdef-1a",
    ] {
        let mut grant = managed_claim();
        grant.node_id = id.into();
        node.apply_claim(grant, 8080);
        assert_eq!(
            node.authorize(&token, SEED),
            Err(StatusCode::FORBIDDEN),
            "{id}"
        );
    }
}

/// Slot `-N` VMs are what the API places every member after the first on;
/// their seed upload was refused with 403 while the node knew slot 0 only.
#[test]
fn managed_seed_opens_for_every_slot_name() {
    let node = node();
    let token = bearer("node-token-0123456789");
    for suffix in ["-1", "-3", "-64", "-32767"] {
        let mut grant = managed_claim();
        grant.node_id = format!("{}{suffix}", grant.node_id);
        node.apply_claim(grant, 8080);
        assert_eq!(node.authorize(&token, SEED), Ok(Caller::Hub), "{suffix}");
    }
}

#[test]
fn managed_seed_requires_the_exact_owner_tag() {
    let node = node();
    let token = bearer("node-token-0123456789");
    for owner in [None, Some("deadbeef"), Some("0123abc"), Some("0123abcd4")] {
        let mut grant = managed_claim();
        grant.owner = owner.map(str::to_owned);
        node.apply_claim(grant, 8080);
        assert_eq!(node.authorize(&token, SEED), Err(StatusCode::FORBIDDEN));
    }
}

#[test]
fn a_role_opens_only_its_routes() {
    let node = node();
    let token = bearer("node-token-0123456789");
    let mut agent = claim(Vec::new());
    agent.role = Some(NodeRole::Agent);
    node.apply_claim(agent, 8080);
    assert_eq!(node.authorize(&token, "/v1/run"), Ok(Caller::Hub));
    for path in ["/v1/queue/start", "/v1/builds/b1/packed"] {
        assert_eq!(
            node.authorize(&token, path),
            Err(StatusCode::FORBIDDEN),
            "{path}"
        );
    }
    let mut runner = claim(Vec::new());
    runner.role = Some(NodeRole::Runner);
    node.apply_claim(runner, 8080);
    assert_eq!(node.authorize(&token, "/v1/queue/start"), Ok(Caller::Hub));
    node.apply_claim(claim(Vec::new()), 8080);
    assert_eq!(
        node.authorize(&token, "/v1/queue/start"),
        Ok(Caller::Hub),
        "a hub before roles opens every route"
    );
}

#[test]
fn a_node_token_opens_nothing_past_its_time() {
    let node = node();
    let token = bearer("node-token-0123456789");
    let mut timed = claim(Vec::new());
    timed.expires_in_secs = Some(24 * 60 * 60);
    node.apply_claim(timed, 8080);
    let now = std::time::Instant::now();
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    assert_eq!(node.authorize_at(&token, "/v1/host", now), Ok(Caller::Hub));
    assert_eq!(
        node.authorize_at(&token, "/v1/host", now + day),
        Err(StatusCode::UNAUTHORIZED)
    );
    node.apply_claim(claim(Vec::new()), 8080);
    assert_eq!(
        node.authorize_at(&token, "/v1/host", now + day * 30),
        Ok(Caller::Hub),
        "a claim with no time lasts until the next"
    );
}

/// The hub renews a runner's claim before its day is up: the new token
/// opens for a day of its own, and the old one opens nothing from then.
#[test]
fn a_renewed_claim_opens_with_its_new_token_only() {
    let node = node();
    let day = std::time::Duration::from_secs(24 * 60 * 60);
    let mut first = claim(Vec::new());
    first.role = Some(NodeRole::Runner);
    first.expires_in_secs = Some(day.as_secs());
    node.apply_claim(first, 8080);
    let mut renewed = claim(Vec::new());
    renewed.role = Some(NodeRole::Runner);
    renewed.expires_in_secs = Some(day.as_secs());
    renewed.node_token = "node-token-renewed-0123".into();
    node.apply_claim(renewed, 8080);
    let now = std::time::Instant::now();
    assert_eq!(
        node.authorize_at(&bearer("node-token-0123456789"), "/v1/queue/page", now),
        Err(StatusCode::UNAUTHORIZED)
    );
    let fresh = bearer("node-token-renewed-0123");
    assert_eq!(
        node.authorize_at(&fresh, "/v1/queue/page", now + day / 2),
        Ok(Caller::Hub)
    );
    assert_eq!(
        node.authorize_at(&fresh, "/v1/queue/page", now + day * 2),
        Err(StatusCode::UNAUTHORIZED)
    );
}

#[cfg(target_os = "linux")]
#[test]
fn recovery_proof_rotates_with_live_claim_but_not_across_restart() {
    let live = node();
    let member = crate::cloud_node::AgentId::from_hex(&"d".repeat(64)).unwrap();
    let mut grant = managed_claim();
    live.apply_claim(grant.clone(), 8080);
    live.host(member);
    assert!(live.recovery_proof().is_none());
    live.recovery_seed
        .set(serde_json::json!({"commit":"verified"}))
        .unwrap();
    let first = live.recovery_proof().unwrap();
    grant.node_token = "replacement-token-0123456789".into();
    live.apply_claim(grant.clone(), 8080);
    let renewed = live.recovery_proof().unwrap();
    assert_ne!(first, renewed);
    assert!(!String::from_utf8(renewed)
        .unwrap()
        .contains(&grant.node_token));
    assert!(live
        .authorize(&bearer("node-token-0123456789"), SEED)
        .is_err());
    assert!(live.authorize(&bearer(&grant.node_token), SEED).is_ok());
    let restarted = node();
    restarted.apply_claim(grant.clone(), 8080);
    restarted.host(member);
    assert!(restarted.recovery_proof().is_none());
    grant.expires_in_secs = Some(0);
    live.apply_claim(grant, 8080);
    assert!(live.recovery_proof().is_none());
}
