//! A turn's node boxd's proxy can't reach because a server its agent
//! started took the machine's domain: the domain is pinned back to the
//! node, and the turn reaches it.

use super::reconnects::answer_claims;
use super::*;
use crate::machine_env::NODE_PORT;
use crate::proxy_port::ProxyPort;

/// The machine [`adopt_machine_at`] places an agent on.
const MACHINE: &str = "aura-sc01-0101";

/// boxd's proxy in front of `fake`'s [`MACHINE`]: it reaches the node,
/// which answers every call, while the machine's domain is on the node's
/// port; else it answers 502 with its HTML page.
async fn proxy_of(fake: &FakeProvider) -> String {
    use axum::http::StatusCode;
    use axum::response::{Html, IntoResponse};
    let fake = fake.clone();
    let app = axum::Router::new().fallback(move || {
        let on_node = fake.proxy_port(MACHINE).port == u32::from(NODE_PORT);
        async move {
            if on_node {
                return StatusCode::OK.into_response();
            }
            (
                StatusCode::BAD_GATEWAY,
                Html("<!DOCTYPE html><html><body>502 Bad Gateway</body></html>"),
            )
                .into_response()
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    tokio::spawn(async move { axum::serve(listener, app).await });
    base
}

#[tokio::test]
async fn a_node_whose_domain_a_dev_server_took_is_reached_again() {
    let (hub, fake, dir) = hub();
    answer_claims(&fake, false);
    let agent = AgentId::generate();
    let project = dir.path().join("project");
    std::fs::create_dir_all(&project).expect("mkdir");
    let base = proxy_of(&fake).await;
    adopt_machine_at(&hub, &fake, (agent, &project, None), &base).await;
    let hex = agent.to_hex();
    // boxd refuses the pin at its claim; then the agent starts Vite.
    fake.refuse_proxy_pins(true);
    hub.fleet.ensure_awake(&hex).await.expect("claimed");
    fake.refuse_proxy_pins(false);
    fake.listen(MACHINE, 5173);
    assert!(
        !hub.node(&hex).expect("claimed").healthy().await,
        "the domain answers boxd's 502"
    );

    let node = hub.revive(&hex).await.expect("reached again");
    assert!(node.healthy().await);
    assert_eq!(fake.proxy_port(MACHINE), ProxyPort::on_node());
}
