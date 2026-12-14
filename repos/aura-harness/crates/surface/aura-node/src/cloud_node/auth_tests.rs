//! Which routes a claim's token opens, and for how long.

use super::super::tests::{bearer, claim, node};
use super::Caller;
use aura_core_protocol::cloud::NodeRole;
use axum::http::StatusCode;

#[test]
fn managed_seed_needs_an_expiring_agent_claim() {
    let node = node();
    let token = bearer("node-token-0123456789");
    let path = "/v1/workspace/seed";
    for role in [
        None,
        Some(NodeRole::Runner),
        Some(NodeRole::Provider),
        Some(NodeRole::Agent),
    ] {
        let mut grant = claim(Vec::new());
        grant.node_id = "aura-agent-install-member".into();
        grant.role = role;
        grant.expires_in_secs = Some(60);
        node.apply_claim(grant, 8080);
        assert_eq!(
            node.authorize(&token, path).is_ok(),
            role == Some(NodeRole::Agent)
        );
    }
    let mut legacy = claim(Vec::new());
    legacy.role = Some(NodeRole::Agent);
    legacy.node_id = "aura-agent-install-member".into();
    legacy.expires_in_secs = None;
    node.apply_claim(legacy, 8080);
    assert_eq!(node.authorize(&token, path), Err(StatusCode::FORBIDDEN));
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
