//! Which routes a claim's token opens, and for how long.

use super::super::tests::{bearer, claim, node};
use super::Caller;
use aura_core_protocol::cloud::NodeRole;
use axum::http::StatusCode;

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
