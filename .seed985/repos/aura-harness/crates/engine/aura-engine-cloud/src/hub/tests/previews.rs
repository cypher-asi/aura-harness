//! Preview links through the hub with the fake provider: a node's links
//! become named proxies to their gates and routes back to the node; a
//! new set reconciles them; a machine whose socket ended or that was
//! destroyed shows none.

use std::time::Duration;

use aura_core_protocol::cloud::{MeshPreview, PreviewRoute};
use aura_core_types::preview::{PreviewLabel, PreviewToken};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::hub::Link;

const MACHINE: &str = "aura-sc01-0101";

fn preview(label: &str, port: u16, gate_port: u16, agent: AgentId) -> MeshPreview {
    MeshPreview {
        label: PreviewLabel::parse(label).unwrap(),
        port,
        gate_port,
        agent_id: agent.to_hex(),
        token: PreviewToken::generate(),
    }
}

/// A link standing in for `hex`'s socket: the frames the hub sends it.
fn listen(hub: &CloudHub, hex: &str) -> mpsc::UnboundedReceiver<MeshFrame> {
    let (frames, rx) = mpsc::unbounded_channel();
    hub.links.lock().insert(
        hex.to_string(),
        Link {
            frames,
            stop: CancellationToken::new(),
        },
    );
    rx
}

/// The next routes the hub sends.
async fn routes(rx: &mut mpsc::UnboundedReceiver<MeshFrame>) -> Vec<PreviewRoute> {
    loop {
        let frame = tokio::time::timeout(Duration::from_secs(10), rx.recv())
            .await
            .expect("routes in time")
            .expect("open");
        if let MeshFrame::PreviewRoutes { routes } = frame {
            return routes;
        }
    }
}

#[tokio::test]
async fn a_nodes_links_become_proxies_to_their_gates_and_routes_back() {
    let (hub, fake, dir) = hub();
    let agent = AgentId::generate();
    adopt_machine(&hub, &fake, agent, dir.path(), None).await;
    let hex = agent.to_hex();
    let mut rx = listen(&hub, &hex);

    let web = preview("web", 5173, 41000, agent);
    hub.note_previews(&hex, vec![web.clone()]);
    let sent = routes(&mut rx).await;
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].domain, format!("web-{MACHINE}.boxd.test"));
    assert_eq!(
        fake.named_proxy_ports(MACHINE),
        [("web".to_string(), 41000)].into(),
        "the proxy reaches the gate, not the app"
    );
    let live = hub.previews_of(&hex);
    assert_eq!(live.len(), 1);
    assert_eq!(live[0].url, sent[0].url(&web.token));
    assert_eq!(live[0].port, 5173);

    // A reconnect with another set: web goes, api comes.
    hub.note_previews(&hex, vec![preview("api", 3000, 41001, agent)]);
    let sent = routes(&mut rx).await;
    assert_eq!(sent[0].label.as_str(), "api");
    assert_eq!(
        fake.named_proxy_ports(MACHINE),
        [("api".to_string(), 41001)].into()
    );

    hub.note_previews(&hex, Vec::new());
    assert!(routes(&mut rx).await.is_empty());
    assert!(
        fake.named_proxy_ports(MACHINE).is_empty(),
        "unpublished closes"
    );
    assert!(hub.previews_of(&hex).is_empty());
}

#[tokio::test]
async fn a_machine_whose_socket_ended_or_that_was_destroyed_shows_no_links() {
    let (hub, fake, dir) = hub();
    let agent = AgentId::generate();
    adopt_machine(&hub, &fake, agent, dir.path(), None).await;
    let hex = agent.to_hex();
    let mut rx = listen(&hub, &hex);
    hub.note_previews(&hex, vec![preview("web", 5173, 41000, agent)]);
    routes(&mut rx).await;
    assert_eq!(hub.previews_of(&hex).len(), 1);

    hub.forget_previews(&hex);
    assert!(hub.previews_of(&hex).is_empty(), "the socket ended");

    hub.note_previews(&hex, vec![preview("web", 5173, 41000, agent)]);
    routes(&mut rx).await;
    hub.fleet.destroy(&hex, "test").await.expect("destroyed");
    assert!(hub.previews_of(&hex).is_empty(), "the machine is gone");
}
